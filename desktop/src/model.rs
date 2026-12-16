use dockyard_core::{Cancel, Id, Job, Name, Outcome, Problem, Queue, State};
use dockyard_sftp::{
    Auth, BatchItem, Direction, Journal, PrivateFiles, Profile, Studio, local_bytes,
};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone)]
pub struct Site {
    pub label: String,
    pub local: PathBuf,
    backend: Backend,
}
#[derive(Clone)]
enum Backend {
    Demo(Arc<tempfile::TempDir>),
    Sftp {
        profile: Arc<Profile>,
        private: PrivateFiles,
        key: PathBuf,
        state: PathBuf,
    },
}
pub enum Request {
    Refresh,
    Resume(Id),
    Review(Id),
    Clear(Id),
    Preview(bool, Name),
    Batch { upload: bool, paths: Vec<PathBuf> },
}
#[derive(Default)]
pub struct Snapshot {
    pub files: [Vec<Name>; 2],
    pub preview: Option<Vec<u8>>,
    pub completed: usize,
    pub skipped: usize,
    pub queued: Vec<BatchItem>,
    pub stopped: Option<State>,
}
impl Snapshot {
    fn record(&mut self, state: State) {
        match state {
            State::Completed => self.completed += 1,
            State::Skipped => self.skipped += 1,
            _ => self.stopped = Some(state),
        }
    }
}
fn io<T>(r: std::io::Result<T>) -> Result<T, Problem> {
    r.map_err(|_| Problem::Io)
}
fn list(dir: &Path) -> Result<Vec<Name>, Problem> {
    let mut files = vec![];
    for entry in io(fs::read_dir(dir))? {
        let entry = io(entry)?;
        if io(entry.file_type())?.is_file()
            && let Some(n) = entry.file_name().to_str().and_then(|s| Name::parse(s).ok())
        {
            files.push(n)
        }
    }
    Ok(files)
}
fn copy(from: &Path, to: &Path, name: &Name, c: &Cancel) -> Result<Outcome, Problem> {
    let data = local_bytes(from, name, c)?;
    let mut stage = io(tempfile::NamedTempFile::new_in(to))?;
    io(stage.write_all(&data))?;
    if c.requested() {
        return Ok(Outcome::Cancelled);
    }
    Ok(match stage.persist_noclobber(to.join(name.as_str())) {
        Ok(_) => Outcome::Published,
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => Outcome::Exists,
        Err(_) => Outcome::LostReply,
    })
}
impl Site {
    pub fn demo(label: &str) -> Result<Self, Problem> {
        let root = Arc::new(io(tempfile::tempdir())?);
        let local = root.path().join("Mac");
        io(fs::create_dir(&local))?;
        for i in 1..=24 {
            let file = format!("photo-{i:02}.ppm");
            io(fs::write(
                local.join(&file),
                format!("P3\n1 1\n255\n{} 128 210\n", i * 10),
            ))?;
            if i <= 2 {
                io(fs::write(root.path().join(file), "Existing copy"))?
            }
        }
        Ok(Self {
            label: label.into(),
            local,
            backend: Backend::Demo(root),
        })
    }
    pub fn connected(args: &[PathBuf]) -> Result<Self, Problem> {
        let [profile, key, state, local] = args else {
            return Err(Problem::Profile);
        };
        Ok(Self {
            label: profile
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(Problem::Profile)?
                .into(),
            local: local.clone(),
            backend: Backend::Sftp {
                profile: Arc::new(Profile::parse(&io(fs::read_to_string(profile))?)?),
                private: PrivateFiles::new(state, profile, Some(key))?,
                key: key.clone(),
                state: state.clone(),
            },
        })
    }
    pub fn run(&self, request: Request, c: Cancel) -> Result<Snapshot, Problem> {
        let connection = match &self.backend {
            Backend::Demo(_) => None,
            Backend::Sftp {
                profile,
                key,
                state,
                ..
            } => Some((profile.connect(Auth::Key(key))?, Journal::open(state)?)),
        };
        let server = match &self.backend {
            Backend::Demo(dir) => dir.path(),
            Backend::Sftp { .. } => Path::new("."),
        };
        let mut view = Snapshot::default();
        let remote = match (&connection, &self.backend) {
            (Some((s, j)), Backend::Sftp { private, .. }) => Some((s, j, private)),
            _ => None,
        };
        match request {
            Request::Refresh => (),
            Request::Resume(id) | Request::Clear(id) | Request::Review(id) => {
                let (s, j, private) = remote.ok_or(Problem::Profile)?;
                let queue = s.queue(j)?;
                let first = queue
                    .first()
                    .filter(|item| item.id == id)
                    .ok_or(Problem::Conflict)?;
                match request {
                    Request::Clear(_) => s.clear_queue(j)?,
                    Request::Review(_) => {
                        let dir = if first.direction == Direction::Download {
                            if io(self.local.canonicalize())? != first.folder {
                                return Err(Problem::Conflict);
                            }
                            Some(self.local.as_path())
                        } else {
                            None
                        };
                        s.review(j, &first.name, dir)?;
                    }
                    _ => s.resume(j, private, &self.local, &c, |_, state| view.record(state))?,
                }
            }
            Request::Preview(local, name) => {
                if local && let Backend::Sftp { private, .. } = &self.backend {
                    private.check(&self.local.join(name.as_str()))?
                }
                view.preview = Some(match (&connection, local) {
                    (_, true) => local_bytes(&self.local, &name, &c)?,
                    (Some((s, _)), false) => s.preview(&name, &c)?,
                    (None, false) => local_bytes(server, &name, &c)?,
                });
            }
            Request::Batch { upload, paths } if remote.is_some() => {
                let (s, j, private) = remote.ok_or(Problem::Profile)?;
                let direction = if upload {
                    Direction::Upload
                } else {
                    Direction::Download
                };
                if !upload && paths.iter().any(|p| p.parent() != Some(&self.local)) {
                    return Err(Problem::Name);
                }
                s.enqueue(j, private, direction, &paths, &c)?;
                s.resume(j, private, &self.local, &c, |_, state| view.record(state))?;
            }
            Request::Batch { upload, paths } => {
                let mut queue = Queue::default();
                let mut roots = Vec::new();
                for (i, p) in paths.into_iter().enumerate() {
                    let name = Name::parse(
                        p.file_name()
                            .and_then(|n| n.to_str())
                            .ok_or(Problem::Name)?,
                    )?;
                    queue.push(Job::new(Id(i as u64), name))?;
                    roots.push(p.parent().ok_or(Problem::Name)?.to_owned());
                }
                while let Some(mut job) = queue.pop() {
                    let dir = &roots[job.id().0 as usize];
                    let state = job.run(|name, _| {
                        if c.requested() {
                            return Outcome::Cancelled;
                        }
                        let (from, to) = if upload {
                            (dir.as_path(), server)
                        } else {
                            (server, self.local.as_path())
                        };
                        copy(from, to, name, &c).unwrap_or_else(Outcome::Failed)
                    })?;
                    view.record(state);
                    if view.stopped.is_some() {
                        break;
                    }
                }
            }
        }
        if let Some((s, j, _)) = remote {
            view.queued = s.queue(j)?;
        }
        // Preserve the publication outcome even if the connection is gone.
        if view.stopped.is_some() {
            return Ok(view);
        }
        view.files = [
            list(&self.local)?,
            match &connection {
                Some((s, _)) => Studio::list(s)?,
                None => list(server)?,
            },
        ];
        if let Backend::Sftp { private, .. } = &self.backend {
            view.files[0].retain(|n| private.check(&self.local.join(n.as_str())).is_ok())
        }
        for files in &mut view.files {
            files.sort_by(|a, b| a.as_str().cmp(b.as_str()))
        }
        Ok(view)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_snapshot() {
        let site = Site::demo("Studio").unwrap();
        let initial = site.run(Request::Refresh, Cancel::default()).unwrap();
        let paths = initial.files[0]
            .iter()
            .map(|n| site.local.join(n.as_str()))
            .collect();

        let result = site
            .run(
                Request::Batch {
                    upload: true,
                    paths,
                },
                Cancel::default(),
            )
            .unwrap();
        let preview = site
            .run(
                Request::Preview(false, result.files[1][0].clone()),
                Cancel::default(),
            )
            .unwrap();

        assert_eq!(site.label, "Studio");
        assert_eq!((result.completed, result.skipped), (22, 2));
        assert_eq!(preview.preview.unwrap(), b"Existing copy");
        assert!(Site::connected(&[]).is_err());
    }
}
