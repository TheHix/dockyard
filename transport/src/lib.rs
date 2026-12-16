mod batch;
mod tree;
pub use batch::{BatchItem, Direction};
pub use tree::{Progress, Selection};
mod journal;
use base64::{Engine, engine::general_purpose::STANDARD_NO_PAD};
use dockyard_core::{Cancel, Name, Outcome, Problem};
pub use journal::Journal;
use sha2::{Digest, Sha256};
use ssh2::{ErrorCode, OpenFlags, OpenType, RenameFlags, Session, Sftp};
use std::{
    fs,
    io::{self, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    time::Duration,
};
type Result<T> = std::result::Result<T, Problem>;
fn io<T, E>(v: std::result::Result<T, E>) -> Result<T> {
    v.map_err(|_| Problem::Io)
}
pub struct Profile {
    host: String,
    port: u16,
    user: String,
    pin: String,
}
pub enum Auth<'a> {
    Agent,
    Key(&'a Path),
    Password(&'a str),
}
impl Profile {
    /// A deliberately small allowlist. Never pass imported settings to a shell.
    pub fn parse(text: &str) -> Result<Self> {
        let mut fields = std::collections::HashMap::new();
        for line in text.lines() {
            let mut parts = line.split_whitespace();
            let Some(k) = parts.next() else { continue };
            if k.starts_with('#') {
                continue;
            }
            let k = k.to_ascii_lowercase();
            if !matches!(k.as_str(), "hostname" | "port" | "user" | "fingerprint") {
                return Err(Problem::Unsupported);
            }
            let value = parts.next().ok_or(Problem::Profile)?;
            if parts.next().is_some() || fields.insert(k, value).is_some() {
                return Err(Problem::Profile);
            }
        }
        let get = |k: &str| fields.get(k).copied().ok_or(Problem::Profile);
        let port = get("port")?.parse().map_err(|_| Problem::Profile)?;
        let pin = get("fingerprint")?;
        if port == 0 || !pin.starts_with("SHA256:") {
            return Err(Problem::Profile);
        }
        Ok(Self {
            host: get("hostname")?.into(),
            port,
            user: get("user")?.into(),
            pin: pin.into(),
        })
    }
    /// Stop at key exchange. The caller must independently verify a new fingerprint.
    pub fn inspect(host: &str, port: u16) -> Result<String> {
        Self::handshake(host, port).map(|(_, fp)| fp)
    }
    fn handshake(host: &str, port: u16) -> Result<(Session, String)> {
        let timeout = Duration::from_secs(10);
        let tcp = io((host, port).to_socket_addrs())?
            .take(4)
            .find_map(|addr| TcpStream::connect_timeout(&addr, timeout).ok())
            .ok_or(Problem::Io)?;
        let mut session = io(Session::new())?;
        session.set_timeout(10000);
        session.set_tcp_stream(tcp);
        io(session.handshake())?;
        let (key, _) = session.host_key().ok_or(Problem::HostKey)?;
        let fp = format!("SHA256:{}", STANDARD_NO_PAD.encode(Sha256::digest(key)));
        Ok((session, fp))
    }
    pub fn connect(&self, auth: Auth<'_>) -> Result<Studio> {
        self.connect_at(auth, &[])
    }
    pub fn connect_at(&self, auth: Auth<'_>, folders: &[Name]) -> Result<Studio> {
        let (session, fp) = Self::handshake(&self.host, self.port)?;
        if fp != self.pin {
            return Err(Problem::HostKey);
        }
        match auth {
            Auth::Key(path) => session.userauth_pubkey_file(&self.user, None, path, None),
            Auth::Agent => session.userauth_agent(&self.user),
            Auth::Password(password) => session.userauth_password(&self.user, password),
        }
        .map_err(|_| Problem::Authentication)?;
        let sftp = io(session.sftp())?;
        let mut root = io(sftp.realpath(Path::new(".")))?;
        if !root.is_absolute() {
            return Err(Problem::Profile);
        }
        let meta = io(sftp.lstat(&root))?;
        if !meta.is_dir() || meta.perm.is_none_or(|mode| mode & 0o022 != 0) {
            return Err(Problem::Profile);
        }
        let home = root.clone();
        let base_scope = format!("{:?}", (&self.pin, &self.user, &home));
        let base = format!(
            "{}:{}:{}:{}",
            self.host.len(),
            self.host,
            self.port,
            base_scope
        );
        // Resolve every component on each new session before scoping the queue.
        for folder in folders {
            if folder.as_str().eq_ignore_ascii_case(".ssh") {
                return Err(Problem::Name);
            }
            root.push(folder.as_str());
            let meta = io(sftp.lstat(&root))?;
            if !meta.is_dir()
                || meta.perm.is_none_or(|m| m & 0o022 != 0)
                || io(sftp.realpath(&root))? != root
            {
                return Err(Problem::Name);
            }
        }
        let scope = format!("{:?}", (&self.pin, &self.user, &root));
        // Preserve the original root queue ID. Nested IDs also encode a safe route back.
        let endpoint = if folders.is_empty() {
            base.clone()
        } else {
            format!(
                "folder:{}:{base}:{}",
                base.len(),
                folders
                    .iter()
                    .map(Name::as_str)
                    .collect::<Vec<_>>()
                    .join("/")
            )
        };
        Ok(Studio {
            home,
            base,
            sftp: std::sync::Arc::new(sftp),
            identity: (self.pin.clone(), self.user.clone()),
            root,
            scope,
            endpoint,
        })
    }
}
enum Source<'a> {
    Direct,
    Queued(dockyard_core::Id),
    Edit(&'a Name, &'a [u8]),
}
#[derive(Clone)]
pub struct Studio {
    identity: (String, String),
    home: PathBuf,
    base: String,
    endpoint: String,
    sftp: std::sync::Arc<Sftp>,
    root: PathBuf,
    scope: String,
}
const MAX: u64 = 32 * 1024 * 1024;
fn read(mut file: impl Read, cancel: &Cancel, mut progress: impl FnMut(usize)) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    let mut chunk = [0; 32768];
    loop {
        if cancel.requested() {
            return Err(Problem::Io);
        }
        let n = io(file.read(&mut chunk))?;
        if n == 0 {
            return Ok(data);
        }
        if data.len() + n > MAX as usize {
            return Err(Problem::Unsupported);
        }
        data.extend_from_slice(&chunk[..n]);
        progress(data.len());
    }
}
fn local(dir: &Path, name: &Name, cancel: &Cancel) -> Result<Vec<u8>> {
    let path = dir.join(name.as_str());
    if !io(path.symlink_metadata())?.is_file() {
        return Err(Problem::Name);
    }
    let mut options = fs::File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = io(options.open(path))?;
    if !io(file.metadata())?.is_file() {
        return Err(Problem::Name);
    }
    read(file, cancel, |_| {})
}
fn finish(r: Result<Outcome>, cancel: &Cancel) -> Outcome {
    match r {
        Ok(o) => o,
        Err(Problem::Io) if cancel.requested() => Outcome::Cancelled,
        Err(e) => Outcome::Failed(e),
    }
}
fn record(j: &Journal, id: i64, o: Outcome) -> Outcome {
    let phase = match o {
        Outcome::Published => "completed",
        Outcome::Exists => "skipped",
        Outcome::Cancelled => "cancelled",
        Outcome::Failed(_) => "failed",
        Outcome::LostReply => return o,
    };
    if j.mark(id, phase).is_err() {
        Outcome::LostReply
    } else {
        o
    }
}
impl Studio {
    fn key(&self, name: &Name) -> String {
        format!("{}:{}", self.scope, name.as_str())
    }
    fn remote(&self, name: &Name, cancel: &Cancel) -> Result<Vec<u8>> {
        self.remote_progress(name, cancel, |_, _| {})
    }
    fn remote_progress(
        &self,
        name: &Name,
        cancel: &Cancel,
        mut progress: impl FnMut(usize, u64),
    ) -> Result<Vec<u8>> {
        let p = self.root.join(name.as_str());
        if !io(self.sftp.lstat(&p))?.is_file() {
            return Err(Problem::Name);
        }
        let mut file = io(self.sftp.open(&p))?;
        let stat = io(file.stat())?;
        if !stat.is_file() {
            return Err(Problem::Name);
        }
        read(file, cancel, |n| progress(n, stat.size.unwrap_or_default()))
    }
    pub fn list(&self) -> Result<Vec<Name>> {
        Ok(self.entries()?.0)
    }
    pub fn home(&self) -> &Path {
        &self.home
    }
    pub fn entries(&self) -> Result<(Vec<Name>, Vec<Name>)> {
        let mut files = Vec::new();
        let mut folders = Vec::new();
        for (path, meta) in io(self.sftp.readdir(&self.root))? {
            let Some(name) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| Name::parse(n).ok())
            else {
                continue;
            };
            if meta.is_file() {
                files.push(name)
            } else if meta.is_dir() && !name.as_str().eq_ignore_ascii_case(".ssh") {
                folders.push(name)
            }
        }
        Ok((files, folders))
    }
    pub fn upload(&self, j: &Journal, dir: &Path, name: &Name, cancel: &Cancel) -> Outcome {
        finish(
            local(dir, name, cancel)
                .and_then(|bytes| self.publish(j, name, &bytes, cancel, Source::Direct, |_| {})),
            cancel,
        )
    }
    pub fn upload_with_progress(
        &self,
        j: &Journal,
        dir: &Path,
        name: &Name,
        cancel: &Cancel,
        progress: impl FnMut(usize),
    ) -> Outcome {
        finish(
            local(dir, name, cancel)
                .and_then(|bytes| self.publish(j, name, &bytes, cancel, Source::Direct, progress)),
            cancel,
        )
    }
    fn publish(
        &self,
        j: &Journal,
        name: &Name,
        data: &[u8],
        cancel: &Cancel,
        source: Source,
        mut progress: impl FnMut(usize),
    ) -> Result<Outcome> {
        let dest = self.root.join(name.as_str());
        let id = j.begin(
            &self.key(name),
            &Sha256::digest(data),
            match source {
                Source::Queued(id) => Some(id),
                _ => None,
            },
        )?;
        match self.sftp.lstat(&dest) {
            Ok(_) => return Ok(record(j, id, Outcome::Exists)),
            Err(e) if e.code() == ErrorCode::SFTP(2) => (),
            Err(_) => return Ok(record(j, id, Outcome::Failed(Problem::Io))),
        }
        let temp = self
            .root
            .join(format!(".dockyard-{:032x}", rand::random::<u128>()));
        let mut file = match self.sftp.open_mode(
            &temp,
            OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUSIVE,
            0o600,
            OpenType::File,
        ) {
            Ok(f) => f,
            Err(_) => return Ok(record(j, id, Outcome::Failed(Problem::Io))),
        };
        let result = (|| {
            let mut sent = 0;
            for chunk in data.chunks(32768) {
                if cancel.requested() {
                    return Ok(Outcome::Cancelled);
                }
                io(file.write_all(chunk))?;
                sent += chunk.len();
                progress(sent);
            }
            io(file.fsync())?;
            io(file.close())?;
            if let Source::Edit(original, version) = source
                && self.remote(original, cancel)? != version
            {
                return Err(Problem::Conflict);
            }
            if cancel.requested() {
                return Ok(Outcome::Cancelled);
            }
            j.mark(id, "pending")?;
            Ok(
                match self.sftp.rename(&temp, &dest, Some(RenameFlags::empty())) {
                    Ok(()) => Outcome::Published,
                    Err(e) if matches!(e.code(), ErrorCode::SFTP(2..=4 | 8..=13)) => {
                        Outcome::Failed(Problem::Io)
                    }
                    Err(_) => Outcome::LostReply,
                },
            )
        })();
        drop(file);
        let outcome = finish(result, cancel);
        if !matches!(outcome, Outcome::Published | Outcome::LostReply) {
            let _ = self.sftp.unlink(&temp);
        }
        Ok(record(j, id, outcome))
    }
    pub fn download(&self, j: &Journal, dir: &Path, name: &Name, cancel: &Cancel) -> Outcome {
        self.receive(j, dir, name, cancel, None, |_, _| {})
    }
    fn receive(
        &self,
        j: &Journal,
        dir: &Path,
        name: &Name,
        cancel: &Cancel,
        selection: Option<dockyard_core::Id>,
        progress: impl FnMut(usize, u64),
    ) -> Outcome {
        finish(
            (|| {
                let canonical = io(dir.canonicalize())?;
                if selection.is_some() && canonical != dir {
                    return Err(Problem::Conflict);
                }
                let check = || {
                    if io(dir.canonicalize())? == canonical {
                        Ok(())
                    } else {
                        Err(Problem::Conflict)
                    }
                };
                let data = self.remote_progress(name, cancel, progress)?;
                check()?;
                let id = j.begin(
                    &journal::local_key(dir, name)?,
                    &Sha256::digest(&data),
                    selection,
                )?;
                let result = (|| {
                    check()?;
                    match dir.join(name.as_str()).symlink_metadata() {
                        Ok(_) => return Ok(Outcome::Exists),
                        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                        Err(_) => return Err(Problem::Io),
                    }
                    let mut stage = io(tempfile::Builder::new()
                        .prefix(".dockyard-")
                        .tempfile_in(dir))?;
                    io(stage.write_all(&data))?;
                    io(stage.as_file().sync_all())?;
                    if cancel.requested() {
                        return Ok(Outcome::Cancelled);
                    }
                    check()?;
                    j.mark(id, "pending")?;
                    Ok(match stage.persist_noclobber(dir.join(name.as_str())) {
                        Ok(_) => Outcome::Published,
                        Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => Outcome::Exists,
                        Err(_) => Outcome::LostReply,
                    })
                })();
                Ok(record(j, id, finish(result, cancel)))
            })(),
            cancel,
        )
    }
    pub fn review(&self, j: &Journal, name: &Name, download_dir: Option<&Path>) -> Result<()> {
        let c = Cancel::default();
        let (key, data) = match download_dir {
            None => (self.key(name), self.remote(name, &c)?),
            Some(dir) => (journal::local_key(dir, name)?, local(dir, name, &c)?),
        };
        j.reconcile(&key, &Sha256::digest(data))
    }
}
#[test]
fn refuse_jump_before_dial() {
    let text = "HostName invalid.example\nProxyJump relay";

    let profile = Profile::parse(text);

    assert!(matches!(profile, Err(Problem::Unsupported)));
}

#[derive(Clone)]
pub struct Draft {
    original: Name,
    base: Vec<u8>,
    dir: PathBuf,
    scope: String,
}
pub struct Reviewed {
    draft: Draft,
    bytes: Vec<u8>,
}
impl Studio {
    pub fn checkout(&self, name: &Name, parent: &Path) -> Result<Draft> {
        let base = self.remote(name, &Cancel::default())?;
        if base.len() > 1024 * 1024 || base.contains(&0) || std::str::from_utf8(&base).is_err() {
            return Err(Problem::Unsupported);
        }
        let mut builder = tempfile::Builder::new();
        let mut options = fs::File::options();
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            builder.permissions(fs::Permissions::from_mode(0o700));
            options.mode(0o600);
        }
        let dir = io(builder.prefix("edit-").tempdir_in(parent))?;
        let mut file = io(options
            .create_new(true)
            .write(true)
            .open(dir.path().join(name.as_str())))?;
        io(file.write_all(&base))?;
        io(file.sync_all())?;
        Ok(Draft {
            original: name.clone(),
            base,
            dir: dir.keep(),
            scope: self.endpoint.clone(),
        })
    }
}
impl Draft {
    pub fn path(&self) -> PathBuf {
        self.dir.join(self.original.as_str())
    }
    pub fn open_in(&self, editor: &Path) -> Result<()> {
        if !editor.is_absolute() {
            return Err(Problem::Profile);
        }
        let status = io(std::process::Command::new(editor)
            .arg(io(self.path().canonicalize())?)
            .status())?;
        if !status.success() {
            return Err(Problem::Io);
        }
        Ok(())
    }
    pub fn compare(&self) -> Result<Reviewed> {
        let bytes = local(&self.dir, &self.original, &Cancel::default())?;
        if bytes.contains(&0) || self.base.len().max(bytes.len()) > 1024 * 1024 {
            return Err(Problem::Unsupported);
        }
        Ok(Reviewed {
            draft: self.clone(),
            bytes,
        })
    }
}
impl Reviewed {
    pub fn diff(&self) -> Result<String> {
        let old = std::str::from_utf8(&self.draft.base).map_err(|_| Problem::Unsupported)?;
        let new = std::str::from_utf8(&self.bytes).map_err(|_| Problem::Unsupported)?;
        Ok(similar::TextDiff::from_lines(old, new)
            .unified_diff()
            .header("Server", "Local copy")
            .to_string())
    }
    pub fn save_copy(&self, studio: &Studio, j: &Journal, copy: &Name, c: &Cancel) -> Outcome {
        if self.draft.scope != studio.endpoint || copy == &self.draft.original {
            return Outcome::Failed(Problem::Conflict);
        }
        finish(
            studio.publish(
                j,
                copy,
                &self.bytes,
                c,
                Source::Edit(&self.draft.original, &self.draft.base),
                |_| {},
            ),
            c,
        )
    }
}

pub fn local_bytes(dir: &Path, name: &Name, cancel: &Cancel) -> Result<Vec<u8>> {
    local(dir, name, cancel)
}
impl Studio {
    pub fn preview(&self, name: &Name, cancel: &Cancel) -> Result<Vec<u8>> {
        self.remote(name, cancel)
    }
}

/// Check every local selection, including Finder drops outside the visible pane.
#[derive(Clone)]
pub struct PrivateFiles {
    directories: Vec<PathBuf>,
    files: Vec<PathBuf>,
}
impl PrivateFiles {
    pub fn new(state: &Path, profile: &Path, key: Option<&Path>) -> Result<Self> {
        let mut files = vec![io(profile.canonicalize())?];
        if let Some(key) = key {
            files.push(io(key.canonicalize())?)
        }
        Ok(Self {
            directories: vec![io(state.canonicalize())?],
            files,
        })
    }
    pub fn reserve_key(&mut self, key: PathBuf) {
        if !self.files.contains(&key) {
            self.files.push(key);
        }
    }
    pub fn include(&mut self, other: &Self) {
        for path in &other.files {
            if !self.files.contains(path) {
                self.files.push(path.clone());
            }
        }
        for path in &other.directories {
            if !self.directories.contains(path) {
                self.directories.push(path.clone());
            }
        }
    }
    pub fn reserved(&self, path: &Path) -> bool {
        path.components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case(".ssh"))
            || self.directories.iter().any(|d| path.starts_with(d))
            || self.files.iter().any(|p| path == p)
    }
    pub fn check(&self, path: &Path) -> Result<()> {
        let meta = io(path.symlink_metadata())?;
        if !meta.is_file() {
            return Err(Problem::Name);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.nlink() != 1 {
                return Err(Problem::Name);
            }
        }
        let path = io(path.canonicalize())?;
        if self.reserved(&path) {
            return Err(Problem::Name);
        }
        Ok(())
    }
}
#[test]
fn protect_connection_files() {
    let root = tempfile::tempdir().unwrap();
    let key = root.path().join("key");
    let profile = root.path().join("profile");
    let state = root.path().join("state");
    fs::create_dir(&state).unwrap();
    let journal = state.join("jobs.sqlite3");
    for p in [&key, &profile, &journal] {
        fs::write(p, "fixture").unwrap()
    }
    let private = PrivateFiles::new(&state, &profile, Some(&key)).unwrap();

    let checks = [key, profile, journal].map(|p| private.check(&p));

    assert_eq!(checks, [Err(Problem::Name); 3]);
    assert!(private.reserved(&root.path().join(".ssh/id_ed25519")));
}
