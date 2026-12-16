#[cfg(test)]
use crate::samples;
use dockyard_core::{Cancel, Id, Job, Name, Problem, State};
use dockyard_sftp::{
    Auth, BatchItem, Direction, Journal, PrivateFiles, Profile, Reviewed, local_bytes,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone)]
pub struct Site {
    pub label: String,
    pub local: PathBuf,
    profile: Arc<Profile>,
    private: PrivateFiles,
    key: Option<PathBuf>,
    state: PathBuf,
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
impl Site {
    pub fn configured(
        label: String,
        profile: Profile,
        key: Option<&Path>,
        state: &Path,
        local: &Path,
    ) -> Result<Self, Problem> {
        let local = io(local.canonicalize())?;
        let state = io(state.canonicalize())?;
        let key = key.map(|k| io(k.canonicalize())).transpose()?;
        let private = PrivateFiles::new(&state, &state, key.as_deref())?;
        if !local.is_dir() || private.reserved(&local) {
            return Err(Problem::Profile);
        }
        Ok(Self {
            label,
            profile: Arc::new(profile),
            private,
            key,
            state,
            local,
        })
    }
    pub fn connected(args: &[PathBuf]) -> Result<Self, Problem> {
        let [profile, key, state, local] = args else {
            return Err(Problem::Profile);
        };
        let mut site = Self::configured(
            profile
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or(Problem::Profile)?
                .into(),
            Profile::parse(&io(fs::read_to_string(profile))?)?,
            Some(key),
            state,
            local,
        )?;
        site.private = PrivateFiles::new(state, profile, Some(key))?;
        Ok(site)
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
        Self::protect(&mut sites)?;
        Ok(sites)
    }
    pub fn protect(sites: &mut [Self]) -> Result<(), Problem> {
        if let Some((first, rest)) = sites.split_first() {
            let mut all = first.private.clone();
            for site in rest {
                all.include(&site.private);
            }
            for site in sites {
                if all.reserved(&site.local) {
                    return Err(Problem::Profile);
                }
                site.private = all.clone();
            }
        }
        Ok(())
    }
    pub fn is_sample_path(&self, path: &Path) -> bool {
        path.parent().and_then(|p| p.canonicalize().ok()).as_ref() == Some(&self.local)
            && (1..=24).any(|i| {
                path.file_name() == Some(std::ffi::OsStr::new(&format!("photo-{i:02}.png")))
            })
    }
    pub fn run(&self, request: Request, c: Cancel) -> Result<Snapshot, Problem> {
        if io(self.state.canonicalize())? != self.state
            || io(self.local.canonicalize())? != self.local
        {
            return Err(Problem::Profile);
        }
        let auth = if let Some(key) = &self.key {
            if io(key.canonicalize())? != *key {
                return Err(Problem::Profile);
            }
            Auth::Key(key)
        } else {
            Auth::Agent
        };
        let studio = self.profile.connect(auth)?;
        let journal = Journal::open(&self.state)?;
        if let Request::Edit(name, editor) = request {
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
        let mut view = Snapshot::default();
        let (s, j, private) = (&studio, &journal, &self.private);
        match request {
            Request::Refresh => (),
            Request::Edit(..) => return Err(Problem::Profile),
            Request::Publish(edit) => {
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
                view.preview = Some(if local {
                    private.check(&self.local.join(name.as_str()))?;
                    local_bytes(&self.local, &name, &c)?
                } else {
                    s.preview(&name, &c)?
                });
            }
            Request::Batch { upload, paths } => {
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
        }
        view.queued = s.queue(j)?;
        // Preserve the publication outcome even if the connection is gone.
        if view.stopped.is_some() {
            return Ok(view);
        }
        view.files = [list(&self.local)?, s.list()?];
        view.files[0].retain(|n| private.check(&self.local.join(n.as_str())).is_ok());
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
        use std::io::Write;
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
}
