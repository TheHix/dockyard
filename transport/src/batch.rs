use crate::{
    Cancel, Journal, Name, Outcome, PrivateFiles, Problem, Progress, Result, Studio, finish, io,
    journal::db, local,
};
use dockyard_core::{Id, Job, Queue, State};
use rusqlite::params;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Upload,
    Download,
}
#[derive(Clone, Debug)]
pub struct BatchItem {
    pub id: Id,
    pub name: Name,
    pub direction: Direction,
    pub folder: PathBuf,
    pub needs_review: bool,
    pub relative: PathBuf,
    pub directory: bool,
    digest: Option<Vec<u8>>,
}
impl BatchItem {
    pub fn local_path(&self) -> PathBuf {
        self.folder.join(&self.relative).join(self.name.as_str())
    }
}
pub(crate) fn absolute(dir: &Path) -> Result<PathBuf> {
    let dir = io(dir.canonicalize())?;
    if !dir.is_dir() || dir.to_str().is_none() {
        return Err(Problem::Name);
    }
    Ok(dir)
}
impl Studio {
    pub fn enqueue(
        &self,
        j: &Journal,
        private: &PrivateFiles,
        direction: Direction,
        paths: &[PathBuf],
        cancel: &Cancel,
    ) -> Result<()> {
        self.enqueue_progress(
            j,
            private,
            direction,
            crate::Selection {
                paths,
                expected_directory: None,
            },
            cancel,
            |_| {},
        )
        .map(|_| ())
    }
    pub fn enqueue_progress(
        &self,
        j: &Journal,
        private: &PrivateFiles,
        direction: Direction,
        selection: crate::Selection,
        cancel: &Cancel,
        mut progress: impl FnMut(Progress),
    ) -> Result<usize> {
        let paths = selection.paths;
        if paths.is_empty() || paths.len() > Queue::LIMIT {
            return Err(Problem::Full);
        }
        if !self.queue(j)?.is_empty() {
            return Err(Problem::QueueOccupied);
        }
        let (plan, skipped) = self.scan(private, direction, selection, cancel, &mut progress)?;
        let tx = db(j.db.unchecked_transaction())?;
        for entry in plan {
            if cancel.requested() {
                return Err(Problem::Io);
            }
            let destination = match direction {
                Direction::Upload => self.scoped(&entry.relative).key(&entry.name),
                Direction::Download => format!(
                    "local:{}",
                    entry
                        .folder
                        .join(&entry.relative)
                        .join(entry.name.as_str())
                        .to_str()
                        .ok_or(Problem::Name)?
                ),
            };
            if db(tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM jobs WHERE destination=?1 AND phase='pending')",
                [&destination],
                |r| r.get::<_, bool>(0),
            ))? {
                return Err(Problem::RetryBlocked);
            }
            if db(tx.execute(
                "INSERT INTO queue(scope,destination,folder,name,upload,digest,relative,directory)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT DO NOTHING",
                params![
                    self.endpoint,
                    destination,
                    entry.folder.to_str(),
                    entry.name.as_str(),
                    direction == Direction::Upload,
                    entry.digest,
                    entry.relative.to_str(),
                    entry.directory
                ],
            ))? == 0
            {
                return Err(Problem::Duplicate);
            }
        }
        db(tx.commit())?;
        Ok(skipped)
    }
    pub fn other_queues(&self, j: &Journal) -> Result<Vec<Vec<Name>>> {
        let prefix = format!("folder:{}:{}:", self.base.len(), self.base);
        let mut stmt=db(j.db.prepare("SELECT DISTINCT scope FROM queue WHERE scope<>?1 AND (scope=?2 OR instr(scope,?3)=1) ORDER BY scope"))?;
        let mut rows = db(stmt.query(params![self.endpoint, self.base, prefix]))?;
        let mut paths = Vec::new();
        while let Some(row) = db(rows.next())? {
            let scope: String = db(row.get(0))?;
            let path = if scope == self.base {
                Vec::new()
            } else {
                scope
                    .strip_prefix(&prefix)
                    .ok_or(Problem::Journal)?
                    .split('/')
                    .map(Name::parse)
                    .collect::<Result<Vec<_>>>()?
            };
            paths.push(path);
        }
        Ok(paths)
    }
    pub fn queue(&self, j: &Journal) -> Result<Vec<BatchItem>> {
        let mut stmt = db(j.db.prepare(
            "SELECT id,name,upload,folder,digest,
            EXISTS(SELECT 1 FROM jobs WHERE destination=q.destination AND phase='pending'),relative,directory
            FROM queue q WHERE scope=?1 ORDER BY id",
        ))?;
        let mut rows = db(stmt.query([&self.endpoint]))?;
        let mut items = Vec::new();
        while let Some(row) = db(rows.next())? {
            items.push(BatchItem {
                id: Id(db(row.get(0))?),
                name: Name::parse(&db(row.get::<_, String>(1))?)?,
                direction: if db(row.get(2))? {
                    Direction::Upload
                } else {
                    Direction::Download
                },
                folder: PathBuf::from(db(row.get::<_, String>(3))?),
                digest: db(row.get(4))?,
                needs_review: db(row.get(5))?,
                relative: crate::tree::relative(&db(row.get::<_, String>(6))?)?,
                directory: db(row.get(7))?,
            });
        }
        Ok(items)
    }
    /// Forget the remaining selections only. A pending publication still blocks new attempts.
    pub fn clear_queue(&self, j: &Journal) -> Result<()> {
        db(j.db.execute("DELETE FROM queue WHERE scope=?1", [&self.endpoint]))?;
        Ok(())
    }
    pub fn review_item(
        &self,
        j: &Journal,
        private: &PrivateFiles,
        local_root: &Path,
        item: &BatchItem,
    ) -> Result<()> {
        // A lost reply is reconciled against the destination even if the source moved.
        if !item.needs_review {
            return Err(Problem::Conflict);
        }
        if item.direction == Direction::Download {
            let parent = item.folder.join(&item.relative);
            if absolute(local_root)? != item.folder || absolute(&parent)? != parent {
                return Err(Problem::Conflict);
            }
            private.check(&item.local_path())?;
            self.review(j, &item.name, Some(&parent))
        } else {
            let mut path = self.root.clone();
            for component in item.relative.iter() {
                path.push(component);
                self.safe_dir(&path)?;
            }
            self.scoped(&item.relative).review(j, &item.name, None)
        }
    }
    pub fn resume(
        &self,
        j: &Journal,
        private: &PrivateFiles,
        local_root: &Path,
        cancel: &Cancel,
        mut report: impl FnMut(&Name, State),
    ) -> Result<()> {
        self.resume_progress(
            j,
            private,
            local_root,
            cancel,
            |item, state| report(&item.name, state),
            |_| {},
        )
    }
    pub fn resume_progress(
        &self,
        j: &Journal,
        private: &PrivateFiles,
        local_root: &Path,
        cancel: &Cancel,
        mut report: impl FnMut(&BatchItem, State),
        mut progress: impl FnMut(Progress),
    ) -> Result<()> {
        let items = self.queue(j)?;
        let total = items.len();
        for (index, item) in items.iter().enumerate() {
            let mut job = Job::new(item.id, item.name.clone());
            let mut update = |bytes, size| {
                progress(Progress::Copying {
                    index,
                    total,
                    path: item.relative.join(item.name.as_str()),
                    bytes,
                    size,
                })
            };
            update(0, 0);
            let state = job.run(|name, _| {
                if cancel.requested() {
                    return Outcome::Cancelled;
                }
                if item.needs_review {
                    return Outcome::LostReply;
                }
                let attempt = (|| {
                    if item.direction == Direction::Download && absolute(local_root)? != item.folder
                    {
                        return Err(Problem::Conflict);
                    }
                    let scoped = self.parents(item, private)?;
                    if cancel.requested() {
                        return Ok(Outcome::Cancelled);
                    }
                    if item.directory || scoped.is_none() {
                        let merged = match scoped {
                            Some(s) => s.directory(item)?,
                            None => false,
                        };
                        db(j.db.execute(
                            "DELETE FROM queue WHERE id=?1 AND scope=?2",
                            params![item.id.0, self.endpoint],
                        ))?;
                        return Ok(if merged {
                            Outcome::Published
                        } else {
                            Outcome::Exists
                        });
                    }
                    let scoped = scoped.ok_or(Problem::Conflict)?;
                    let parent = item.folder.join(&item.relative);
                    match item.direction {
                        Direction::Upload => {
                            private.check(&item.local_path())?;
                            let data = local(&parent, name, cancel)?;
                            if item.digest.as_deref() != Some(&Sha256::digest(&data)[..]) {
                                return Err(Problem::Conflict);
                            }
                            scoped.publish(
                                j,
                                name,
                                &data,
                                cancel,
                                crate::Source::Queued(item.id),
                                |n| update(n, data.len() as u64),
                            )
                        }
                        Direction::Download => {
                            Ok(scoped.receive(j, &parent, name, cancel, Some(item.id), update))
                        }
                    }
                })();
                finish(attempt, cancel)
            })?;
            report(item, state);
            if !matches!(state, State::Completed | State::Skipped) {
                break;
            }
        }
        Ok(())
    }
}
