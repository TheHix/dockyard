use crate::samples;
use dockyard_core::{Cancel, Id, Job, Name, Outcome, Problem, Queue, State};
use dockyard_sftp::{
    Auth, BatchItem, Direction, Journal, PrivateFiles, Profile, Reviewed, Studio, local_bytes,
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
pub struct Edit {
    pub path: PathBuf,
    pub copy: Name,
    pub diff: String,
    reviewed: Reviewed,
}
pub enum Request {
    Edit(Name, PathBuf),
    Publish(Arc<Edit>),
    Refresh,
    VerifyDemo,
    Resume(Id),
    Review(Id),
    Clear(Id),
    Preview(bool, Name),
    Batch { upload: bool, paths: Vec<PathBuf> },
}
#[derive(Default)]
pub struct Snapshot {
    pub files: [Vec<Name>; 2],
    pub edit: Option<Arc<Edit>>,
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
            let file = samples::name(i);
            io(fs::write(local.join(&file), samples::image(i)?))?;
            if i <= 2 {
                io(fs::write(root.path().join(file), samples::image(i + 24)?))?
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
            local: io(local.canonicalize())?,
            backend: Backend::Sftp {
                profile: Arc::new(Profile::parse(&io(fs::read_to_string(profile))?)?),
                private: PrivateFiles::new(state, profile, Some(key))?,
                key: io(key.canonicalize())?,
                state: io(state.canonicalize())?,
            },
        })
    }
    pub fn profiles(args: &[PathBuf]) -> Result<Vec<Self>, Problem> {
        let (groups, rest) = args.as_chunks::<4>();
        if !rest.is_empty() {
            return Err(Problem::Profile);
        }
        let mut sites = groups
            .iter()
            .map(|g| Self::connected(g))
            .collect::<Result<Vec<_>, _>>()?;
        let mut all: Option<PrivateFiles> = None;
        for site in &sites {
            if let Backend::Sftp { private, .. } = &site.backend {
                match &mut all {
                    Some(set) => set.include(private),
                    None => all = Some(private.clone()),
                }
            }
        }
        if let Some(all) = all {
            for site in &mut sites {
                if all.reserved(&io(site.local.canonicalize())?) {
                    return Err(Problem::Profile);
                }
                if let Backend::Sftp { private, .. } = &mut site.backend {
                    *private = all.clone();
                }
            }
        }
        Ok(sites)
    }
    pub fn is_sample_path(&self, path: &Path) -> bool {
        path.parent().and_then(|p| p.canonicalize().ok()).as_ref() == Some(&self.local)
            && (1..=24).any(|i| path.file_name() == Some(std::ffi::OsStr::new(&samples::name(i))))
    }
    pub fn supports_edit(&self) -> bool {
        matches!(self.backend, Backend::Sftp { .. })
    }
    pub fn run(&self, request: Request, c: Cancel) -> Result<Snapshot, Problem> {
        let connection = match &self.backend {
            Backend::Demo(_) => None,
            Backend::Sftp {
                profile,
                key,
                state,
                ..
            } => {
                if io(key.canonicalize())? != *key
                    || io(state.canonicalize())? != *state
                    || io(self.local.canonicalize())? != self.local
                {
                    return Err(Problem::Profile);
                }
                Some((profile.connect(Auth::Key(key))?, Journal::open(state)?))
            }
        };
        if let Request::Edit(name, editor) = request {
            let (studio, journal) = connection.ok_or(Problem::Profile)?;
            let draft = studio.checkout(&name, &self.local)?;
            drop(journal);
            drop(studio);
            if c.requested() {
                return Err(Problem::Io);
            }
            draft.open_in(&editor)?;
            let reviewed = draft.compare()?;
            let edit = Edit {
                path: draft.path(),
                copy: Name::parse(&format!("{}.edited", name.as_str()))?,
                diff: reviewed.diff()?,
                reviewed,
            };
            return Ok(Snapshot {
                edit: Some(Arc::new(edit)),
                ..Snapshot::default()
            });
        }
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
            Request::VerifyDemo => {
                if remote.is_some() {
                    return Err(Problem::Profile);
                }
                for i in 1..=24 {
                    let n = Name::parse(&samples::name(i))?;
                    if local_bytes(&self.local, &n, &c)? != samples::image(i)?
                        || local_bytes(server, &n, &c)?
                            != samples::image(if i <= 2 { i + 24 } else { i })?
                    {
                        return Err(Problem::Conflict);
                    }
                }
            }
            Request::Edit(..) => return Err(Problem::Profile),
            Request::Publish(edit) => {
                let (s, j, _) = remote.ok_or(Problem::Profile)?;
                if edit.diff.is_empty() {
                    return Err(Problem::Conflict);
                }
                let mut job = Job::new(Id(0), edit.copy.clone());
                view.record(job.run(|name, _| edit.reviewed.save_copy(s, j, name, &c))?);
                if view.stopped.is_some() || view.skipped > 0 {
                    view.edit = Some(edit)
                }
            }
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
    #[ignore = "Run scripts/openssh.sh --local-check"]
    fn local_sftp() {
        use sha2::Digest;
        let root = PathBuf::from(std::env::var_os("DOCKYARD_FIXTURE").unwrap());
        let local = root.join("Mac");
        let remote = root.join("remote");
        let seed = root.join("seed");
        for dir in [&local, &seed, &root.join("state")] {
            fs::create_dir(dir).unwrap();
        }
        let args = [
            root.join("Loopback"),
            root.join("client"),
            root.join("state"),
            local.clone(),
        ];
        let sites = Site::profiles(&args).unwrap();
        let [site] = sites.as_slice() else {
            panic!("Expected only Loopback")
        };
        let run = |request| site.run(request, Cancel::default()).unwrap();
        // Confirm the server started in the fixture before attempting any write.
        let marker = format!("{}.txt", root.file_name().unwrap().to_str().unwrap());
        fs::write(remote.join(&marker), b"local fixture").unwrap();
        let initial = run(Request::Refresh);
        assert_eq!(initial.files[1], [Name::parse(&marker).unwrap()]);
        fs::remove_file(remote.join(marker)).unwrap();
        for i in 1..=24 {
            fs::write(local.join(samples::name(i)), samples::image(i).unwrap()).unwrap();
        }
        for i in 1..=2 {
            fs::write(seed.join(samples::name(i)), samples::image(i + 24).unwrap()).unwrap();
        }
        let upload = |folder: &Path, count| {
            run(Request::Batch {
                upload: true,
                paths: (1..=count).map(|i| folder.join(samples::name(i))).collect(),
            })
        };

        // Keep independent expectations for the manual Finder drop, too.
        let mut manifest = fs::File::create(root.join("expected.sha256")).unwrap();
        for i in 1..=24 {
            let name = samples::name(i);
            for (folder, source) in [
                ("Mac", &local),
                ("remote", if i <= 2 { &seed } else { &local }),
            ] {
                let bytes = fs::read(source.join(&name)).unwrap();
                writeln!(
                    manifest,
                    "{:x}  {folder}/{name}",
                    sha2::Sha256::digest(bytes)
                )
                .unwrap();
            }
        }
        let sent = upload(&seed, 2);
        // Leave the other 22 transfers for Finder in an interactive session.
        let count = if std::env::var_os("DOCKYARD_INTERACTIVE").is_some() {
            2
        } else {
            24
        };
        let batch = upload(&local, count);
        let mut download_args = args;
        download_args[3] = root.join("received");
        fs::create_dir(&download_args[3]).unwrap();
        let receiver = Site::connected(&download_args).unwrap();
        let received = receiver
            .run(
                Request::Batch {
                    upload: false,
                    paths: (1..=2)
                        .map(|i| receiver.local.join(samples::name(i)))
                        .collect(),
                },
                Cancel::default(),
            )
            .unwrap();

        assert_eq!(
            (sent.completed, batch.skipped, received.completed),
            (2, 2, 2)
        );
        assert_eq!(batch.completed, usize::from(count - 2));
        for i in 1..=count {
            let expected = samples::image(if i <= 2 { i + 24 } else { i }).unwrap();
            assert_eq!(fs::read(remote.join(samples::name(i))).unwrap(), expected);
            if i <= 2 {
                assert_eq!(
                    fs::read(receiver.local.join(samples::name(i))).unwrap(),
                    expected
                );
            }
            assert_eq!(
                fs::read(local.join(samples::name(i))).unwrap(),
                samples::image(i).unwrap()
            );
        }
    }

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

        assert!(site.is_sample_path(&site.local.join(samples::name(1))));
        assert!(!site.is_sample_path(&site.local.join("../client")));
        assert!(!site.is_sample_path(&site.local.join("client")));
        assert_eq!(site.label, "Studio");
        assert_eq!((result.completed, result.skipped), (22, 2));
        assert_eq!(preview.preview.unwrap(), samples::image(25).unwrap());
        site.run(Request::VerifyDemo, Cancel::default()).unwrap();
        fs::write(site.local.join(samples::name(1)), b"changed").unwrap();
        assert!(matches!(
            site.run(Request::VerifyDemo, Cancel::default()),
            Err(Problem::Conflict)
        ));
        assert!(Site::connected(&[]).is_err());
    }
}
