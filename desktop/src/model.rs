use crate::navigation::{Location, Move, Pane};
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
    local_root: PathBuf,
    locations: [Location; 2],
    profile: Arc<Profile>,
    home: Arc<std::sync::OnceLock<PathBuf>>,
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
    PaneDrop {
        upload: bool,
        path: PathBuf,
        directory: bool,
    },
    Batch {
        upload: bool,
        paths: Vec<PathBuf>,
    },
}
#[derive(Default)]
pub struct Snapshot {
    pub files: [Vec<Name>; 2],
    pub folders: [Vec<Name>; 2],
    pub edit: Option<Arc<Edit>>,
    pub preview: Option<Vec<u8>>,
    pub completed: usize,
    pub skipped: usize,
    pub directories: usize,
    pub conflicts: Vec<PathBuf>,
    pub queued: Vec<BatchItem>,
    pub other_queues: Vec<Vec<Name>>,
    pub stopped: Option<State>,
}
impl Snapshot {
    fn record_entry(&mut self, item: &BatchItem, state: State) {
        if state == State::Skipped && self.conflicts.len() < 20 {
            self.conflicts.push(item.relative.join(item.name.as_str()));
        }
        if item.directory && state == State::Completed {
            self.directories += 1;
        } else {
            self.record(state)
        }
    }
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
fn list(dir: &Path, private: &PrivateFiles) -> Result<(Vec<Name>, Vec<Name>), Problem> {
    let mut folders = vec![];
    let mut files = vec![];
    for entry in io(fs::read_dir(dir))? {
        let entry = io(entry)?;
        let kind = io(entry.file_type())?;
        if let Some(n) = entry.file_name().to_str().and_then(|s| Name::parse(s).ok()) {
            if kind.is_file() && private.check(&entry.path()).is_ok() {
                files.push(n)
            } else if kind.is_dir() && !private.reserved(&entry.path()) {
                folders.push(n)
            }
        }
    }
    Ok((files, folders))
}
impl Site {
    pub fn location(&self, pane: Pane) -> &Location {
        &self.locations[pane as usize]
    }
    pub fn navigate(&self, pane: Pane, step: Move) -> Result<Self, Problem> {
        let mut next = self.clone();
        next.locations[pane as usize].apply(step)?;
        if pane == Pane::Local {
            let mut local = self.local_root.clone();
            for component in next.location(pane).path() {
                local.push(component.as_str());
            }
            next.local = local;
        }
        Ok(next)
    }
    fn check_local(&self) -> Result<(), Problem> {
        let mut path = self.local_root.clone();
        for part in self.location(Pane::Local).path() {
            path.push(part.as_str());
            if !io(path.symlink_metadata())?.is_dir() {
                return Err(Problem::Name);
            }
        }
        if self.local != path
            || self.private.reserved(&path)
            || io(path.canonicalize())? != path
            || !path.is_dir()
        {
            return Err(Problem::Profile);
        }
        Ok(())
    }
    pub(crate) fn reserve_key(&mut self, path: PathBuf) {
        self.private.reserve_key(path);
    }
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
            local_root: local.clone(),
            locations: Default::default(),
            profile: Arc::new(profile),
            home: Arc::default(),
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
        self.run_progress(request, c, |_| {})
    }
    pub fn run_progress(
        &self,
        request: Request,
        c: Cancel,
        mut progress: impl FnMut(dockyard_sftp::Progress),
    ) -> Result<Snapshot, Problem> {
        self.check_local()?;
        if io(self.state.canonicalize())? != self.state {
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
        let studio = self
            .profile
            .connect_at(auth, self.location(Pane::Remote).path())?;
        if self.home.get_or_init(|| studio.home().to_owned()) != studio.home() {
            return Err(Problem::Conflict);
        }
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
        let (request, expected_directory) = match request {
            Request::PaneDrop {
                upload,
                path,
                directory,
            } => (
                Request::Batch {
                    upload,
                    paths: vec![path],
                },
                Some(directory),
            ),
            other => (other, None),
        };
        match request {
            Request::PaneDrop { .. } => return Err(Problem::Profile),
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
                    Request::Review(_) => s.review_item(j, private, &self.local, first)?,
                    _ => s.resume_progress(
                        j,
                        private,
                        &self.local,
                        &c,
                        |item, state| view.record_entry(item, state),
                        progress,
                    )?,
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
                match s.enqueue_progress(
                    j,
                    private,
                    direction,
                    dockyard_sftp::Selection {
                        paths: &paths,
                        expected_directory,
                    },
                    &c,
                    &mut progress,
                ) {
                    Ok(skipped) => view.skipped = skipped,
                    Err(Problem::Io) if c.requested() => {
                        view.stopped = Some(State::Cancelled);
                        return Ok(view);
                    }
                    Err(e) => return Err(e),
                }
                s.resume_progress(
                    j,
                    private,
                    &self.local,
                    &c,
                    |item, state| view.record_entry(item, state),
                    progress,
                )?;
            }
        }
        view.queued = s.queue(j)?;
        view.other_queues = s.other_queues(j)?;
        // Preserve the publication outcome even if the connection is gone.
        if view.stopped.is_some() {
            return Ok(view);
        }
        (view.files[0], view.folders[0]) = list(&self.local, private)?;
        (view.files[1], view.folders[1]) = s.entries()?;
        for files in view.files.iter_mut().chain(view.folders.iter_mut()) {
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
        if count == 24 {
            exercise_navigation(site, &root);
            exercise_tree(site, &root);
        }
    }
    fn exercise_navigation(site: &Site, root: &Path) {
        use std::os::unix::fs::symlink;
        let local = root.join("Mac");
        let remote = root.join("remote");
        let source = local.join("Local files/Лето");
        let dest = remote.join("Media/2026");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&dest).unwrap();
        fs::write(source.join("upload.txt"), b"local nested").unwrap();
        fs::write(dest.join("download.txt"), b"remote nested").unwrap();
        for dir in [&local, &remote] {
            symlink(root, dir.join("outside")).unwrap();
            fs::create_dir(dir.join(".ssh")).unwrap();
        }
        let enter =
            |s: &Site, p, n: &str| s.navigate(p, Move::Enter(Name::parse(n).unwrap())).unwrap();
        let refresh = |s: &Site| s.run(Request::Refresh, Cancel::default());
        let initial = refresh(site).unwrap();
        let mut stale = site.clone();
        stale.home = Arc::new(std::sync::OnceLock::from(PathBuf::from(
            "/different-test-root",
        )));
        assert!(matches!(refresh(&stale), Err(Problem::Conflict)));
        assert_eq!(initial.folders[0], [Name::parse("Local files").unwrap()]);
        assert_eq!(initial.folders[1], [Name::parse("Media").unwrap()]);
        for pane in [Pane::Local, Pane::Remote] {
            for bad in ["outside", ".ssh"] {
                assert!(refresh(&enter(site, pane, bad)).is_err())
            }
        }

        let left = enter(
            &enter(site, Pane::Local, "Local files"),
            Pane::Local,
            "Лето",
        );
        let right = enter(&enter(&left, Pane::Remote, "Media"), Pane::Remote, "2026");
        let transfer = |upload, n: &str| {
            right
                .run(
                    Request::Batch {
                        upload,
                        paths: vec![source.join(n)],
                    },
                    Cancel::default(),
                )
                .unwrap()
        };
        let sent = transfer(true, "upload.txt");
        let received = transfer(false, "download.txt");

        assert_eq!((sent.completed, received.completed), (1, 1));
        assert_eq!(fs::read(dest.join("upload.txt")).unwrap(), b"local nested");
        assert_eq!(
            fs::read(source.join("download.txt")).unwrap(),
            b"remote nested"
        );
        assert!(!remote.join("upload.txt").exists());
        assert!(!local.join("download.txt").exists());
        assert_eq!(transfer(true, "upload.txt").skipped, 1);

        // A pending upload belongs to the target directory even when the name is identical.
        let pending = Cancel::default();
        let studio = right
            .profile
            .connect_at(
                Auth::Key(right.key.as_deref().unwrap()),
                right.location(Pane::Remote).path(),
            )
            .unwrap();
        fs::write(source.join("pending.txt"), b"queued").unwrap();
        let j = Journal::open(&right.state).unwrap();
        studio
            .enqueue(
                &j,
                &right.private,
                Direction::Upload,
                &[source.join("pending.txt")],
                &pending,
            )
            .unwrap();
        drop(j);
        let id = refresh(&right).unwrap().queued[0].id;
        let reopened = refresh(&left).unwrap();
        assert!(reopened.queued.is_empty());
        assert_eq!(reopened.other_queues, [right.location(Pane::Remote).path()]);
        assert!(refresh(&right).unwrap().other_queues.is_empty());
        assert!(matches!(
            left.run(Request::Resume(id), Cancel::default()),
            Err(Problem::Conflict)
        ));
        assert_eq!(
            right
                .run(Request::Resume(id), Cancel::default())
                .unwrap()
                .completed,
            1
        );
        assert!(refresh(&left).unwrap().other_queues.is_empty());
        assert!(dest.join("pending.txt").exists());
        assert!(!remote.join("pending.txt").exists());

        fs::rename(&dest, remote.join("moved")).unwrap();
        symlink(root, &dest).unwrap();
        assert!(refresh(&right).is_err());
        let up = right.navigate(Pane::Remote, Move::Ancestor(0)).unwrap();
        assert_eq!(up.local, source);
        assert!(refresh(&up).is_ok());
        fs::rename(&source, local.join("moved")).unwrap();
        symlink(root, &source).unwrap();
        assert!(refresh(&up).is_err());
    }
    fn exercise_tree(site: &Site, root: &Path) {
        use dockyard_sftp::Progress;
        use std::os::unix::fs::symlink;
        let local = &site.local;
        let remote = root.join("remote");
        for upload in [true, false] {
            let folder = if upload { "Outbound" } else { "Inbound" };
            let src = if upload { local } else { &remote }.join(folder);
            let dst = if upload { &remote } else { local }.join(folder);
            for dir in ["one/two/empty", "existing", "blocked", "unsafe", ".ssh"] {
                fs::create_dir_all(src.join(dir)).unwrap();
            }
            fs::create_dir_all(dst.join("existing")).unwrap();
            fs::create_dir(dst.join("as-folder")).unwrap();
            fs::write(dst.join("blocked"), b"keep file").unwrap();
            fs::write(dst.join("existing/keep"), b"original").unwrap();
            fs::write(src.join("existing/keep"), b"do not replace").unwrap();
            fs::write(src.join("blocked/no"), b"no").unwrap();
            fs::write(src.join("unsafe/no"), b"no").unwrap();
            fs::write(src.join(".ssh/no"), b"no").unwrap();
            fs::write(src.join("as-folder"), b"no").unwrap();
            fs::write(src.join("one/two/data"), vec![77; 135000]).unwrap();
            symlink(root, src.join("loop")).unwrap();
            symlink(root, dst.join("unsafe")).unwrap();
            for i in 0..68 {
                fs::write(src.join(format!("one/two/tiny{i}")), i.to_string()).unwrap();
            }
            let batch = || Request::Batch {
                upload,
                paths: vec![local.join(folder)],
            };
            let stop = Cancel::default();
            assert!(matches!(
                site.run(
                    Request::PaneDrop {
                        upload,
                        path: local.join(folder),
                        directory: false
                    },
                    Cancel::default()
                ),
                Err(Problem::Conflict)
            ));
            let scanned = site
                .run_progress(batch(), stop.clone(), |p| {
                    if matches!(p, Progress::Scanning(3)) {
                        stop.request()
                    }
                })
                .unwrap();
            assert_eq!(scanned.stopped, Some(State::Cancelled));
            assert!(scanned.queued.is_empty());
            assert!(!dst.join("one").exists());

            let stop = Cancel::default();
            let mut observed = false;
            let partial = site
                .run_progress(batch(), stop.clone(), |p| {
                    if let Progress::Copying {
                        index,
                        total,
                        path,
                        bytes,
                        ..
                    } = p
                        && path.ends_with("data")
                        && bytes >= 32768
                    {
                        assert!(total > 64 && index < total);
                        observed = true;
                        stop.request();
                    }
                })
                .unwrap();

            assert!(observed);
            assert_eq!(partial.stopped, Some(State::Cancelled));
            assert_eq!(partial.queued[0].name.as_str(), "data");
            assert!(!dst.join("one/two/data").exists());
            assert!(fs::read_dir(dst.join("one/two")).unwrap().next().is_none());
            let reopened = Site::connected(&[
                root.join("Loopback"),
                root.join("client"),
                root.join("state"),
                local.clone(),
            ])
            .unwrap();
            let queued = reopened
                .run(Request::Refresh, Cancel::default())
                .unwrap()
                .queued;
            let result = reopened
                .run(Request::Resume(queued[0].id), Cancel::default())
                .unwrap();

            assert!(result.queued.is_empty());
            assert_eq!(result.completed, 69);
            assert!(dst.join("one/two/empty").is_dir());
            assert_eq!(
                fs::read(dst.join("one/two/data")).unwrap(),
                vec![77; 135000]
            );
            for i in 0..68 {
                assert_eq!(
                    fs::read_to_string(dst.join(format!("one/two/tiny{i}"))).unwrap(),
                    i.to_string()
                );
            }
            assert_eq!(fs::read(dst.join("existing/keep")).unwrap(), b"original");
            assert_eq!(fs::read(dst.join("blocked")).unwrap(), b"keep file");
            assert!(dst.join("as-folder").is_dir());
            assert!(
                !root.join("no").exists()
                    && !dst.join(".ssh").exists()
                    && !dst.join("loop").exists()
            );
            assert!(partial.skipped >= 5);
            assert!(
                partial
                    .conflicts
                    .iter()
                    .any(|p| p.ends_with("existing/keep"))
            );
        }
    }
}
