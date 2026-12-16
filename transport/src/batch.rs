use crate::{
    Cancel, Journal, Name, Outcome, PrivateFiles, Problem, Result, Studio, finish, io,
    journal::{db, local_key},
    local,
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
    digest: Option<Vec<u8>>,
}
fn absolute(dir: &Path) -> Result<PathBuf> {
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
        if paths.is_empty() || paths.len() > Queue::LIMIT {
            return Err(Problem::Full);
        }
        let tx = db(j.db.unchecked_transaction())?;
        if db(tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM queue WHERE scope=?1)",
            [&self.endpoint],
            |r| r.get::<_, bool>(0),
        ))? {
            return Err(Problem::QueueOccupied);
        }
        for path in paths {
            if cancel.requested() {
                return Err(Problem::Io);
            }
            let name = Name::parse(
                path.file_name()
                    .and_then(|n| n.to_str())
                    .ok_or(Problem::Name)?,
            )?;
            let dir = absolute(path.parent().ok_or(Problem::Name)?)?;
            let (destination, digest) = match direction {
                Direction::Upload => {
                    private.check(path)?;
                    let bytes = local(&dir, &name, cancel)?;
                    (self.key(&name), Some(Sha256::digest(bytes).to_vec()))
                }
                Direction::Download => {
                    if private.reserved(&dir.join(name.as_str())) {
                        return Err(Problem::Name);
                    }
                    (local_key(&dir, &name)?, None)
                }
            };
            if db(tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM jobs WHERE destination=?1 AND phase='pending')",
                [&destination],
                |r| r.get::<_, bool>(0),
            ))? {
                return Err(Problem::RetryBlocked);
            }
            let n = db(tx.execute(
                "INSERT INTO queue(scope,destination,folder,name,upload,digest)
                VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT DO NOTHING",
                params![
                    self.endpoint,
                    destination,
                    dir.to_str(),
                    name.as_str(),
                    direction == Direction::Upload,
                    digest
                ],
            ))?;
            if n == 0 {
                return Err(Problem::Duplicate);
            }
        }
        db(tx.commit())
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
            EXISTS(SELECT 1 FROM jobs WHERE destination=q.destination AND phase='pending')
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
            });
        }
        Ok(items)
    }
    /// Forget the remaining selections only. A pending publication still blocks new attempts.
    pub fn clear_queue(&self, j: &Journal) -> Result<()> {
        db(j.db.execute("DELETE FROM queue WHERE scope=?1", [&self.endpoint]))?;
        Ok(())
    }
    pub fn resume(
        &self,
        j: &Journal,
        private: &PrivateFiles,
        local_root: &Path,
        cancel: &Cancel,
        mut report: impl FnMut(&Name, State),
    ) -> Result<()> {
        for item in self.queue(j)? {
            let mut job = Job::new(item.id, item.name);
            let state = job.run(|name, _| {
                if cancel.requested() {
                    return Outcome::Cancelled;
                }
                if item.needs_review {
                    return Outcome::LostReply;
                }
                let attempt = (|| {
                    if absolute(&item.folder)? != item.folder {
                        return Err(Problem::Conflict);
                    }
                    match item.direction {
                        Direction::Upload => {
                            private.check(&item.folder.join(name.as_str()))?;
                            let data = local(&item.folder, name, cancel)?;
                            if item.digest.as_deref() != Some(&Sha256::digest(&data)[..]) {
                                return Err(Problem::Conflict);
                            }
                            self.publish(
                                j,
                                name,
                                &data,
                                cancel,
                                crate::Source::Queued(item.id),
                                |_| {},
                            )
                        }
                        Direction::Download => {
                            if absolute(local_root)? != item.folder
                                || private.reserved(&item.folder.join(name.as_str()))
                            {
                                return Err(Problem::Conflict);
                            }
                            Ok(self.receive(j, &item.folder, name, cancel, Some(item.id)))
                        }
                    }
                })();
                finish(attempt, cancel)
            })?;
            report(job.name(), state);
            if !matches!(state, State::Completed | State::Skipped) {
                break;
            }
        }
        Ok(())
    }
}
