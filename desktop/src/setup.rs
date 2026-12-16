//! Interactive setup never stores a password, private key or agent response.
use crate::model::{Request, Site, Snapshot};
use dockyard_core::{Cancel, Problem};
use dockyard_sftp::Profile;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setup {
    pub host: String,
    pub port: String,
    pub user: String,
    pub agent: bool,
    pub key: Option<PathBuf>,
    pub folder: Option<PathBuf>,
}
pub enum Attempt {
    Verify(String),
    Connected(Vec<Site>, Box<Snapshot>),
}
fn io<T>(r: io::Result<T>) -> Result<T, Problem> {
    r.map_err(|_| Problem::Journal)
}
fn state_dir(path: &Path) -> Result<(), Problem> {
    io(fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path))?;
    let meta = io(path.symlink_metadata())?;
    if !meta.is_dir() || meta.mode() & 0o077 != 0 {
        return Err(Problem::Journal);
    }
    Ok(())
}
fn private_file(path: &Path) -> io::Result<fs::File> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.nlink() != 1 || meta.mode() & 0o077 != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}
fn read_pin(path: &Path) -> io::Result<String> {
    let file = private_file(path)?;
    let mut pin = String::new();
    file.take(51).read_to_string(&mut pin)?;
    if pin.len() != 50
        || !pin.starts_with("SHA256:")
        || !pin[7..]
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"+/".contains(&c))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(pin)
}
const MAX_PROFILE: u64 = 32768;

fn servers_dir(state: &Path) -> Result<PathBuf, Problem> {
    state_dir(state)?;
    let dir = state.join("servers-v1");
    state_dir(&dir)?;
    Ok(dir)
}
impl Setup {
    pub fn label(&self) -> String {
        format!("{}@{}:{}", self.user, self.host, self.port)
    }
    fn filename(&self) -> String {
        format!("{:x}.json", Sha256::digest(self.label()))
    }
    fn save(&self, state: &Path) -> Result<(), Problem> {
        let dir = servers_dir(state)?;
        let bytes = serde_json::to_vec(self).map_err(|_| Problem::Journal)?;
        if bytes.len() as u64 > MAX_PROFILE {
            return Err(Problem::Journal);
        }
        let mut file = io(tempfile::NamedTempFile::new_in(&dir))?;
        io(file.write_all(&bytes))?;
        io(file.as_file().sync_all())?;
        file.persist(dir.join(self.filename()))
            .map_err(|_| Problem::Journal)?;
        Ok(())
    }
    pub fn forget(&self, state: &Path) -> Result<(), Problem> {
        io(fs::remove_file(servers_dir(state)?.join(self.filename())))
    }
    pub fn saved(state: &Path) -> Result<Vec<Self>, Problem> {
        let mut profiles = Vec::new();
        for entry in io(fs::read_dir(servers_dir(state)?))? {
            let path = io(entry)?.path();
            if path.extension().is_none_or(|x| x != "json") {
                continue;
            }
            let file = io(private_file(&path))?;
            if io(file.metadata())?.len() > MAX_PROFILE {
                return Err(Problem::Journal);
            }
            let saved: Setup = serde_json::from_reader(file.take(MAX_PROFILE + 1))
                .map_err(|_| Problem::Journal)?;
            if path.file_name() != Some(std::ffi::OsStr::new(&saved.filename()))
                || !saved.valid_address()
                || saved.folder.as_deref().is_none_or(|p| !p.is_absolute())
                || saved.agent == saved.key.is_some()
                || saved.key.as_ref().is_some_and(|p| !p.is_absolute())
            {
                return Err(Problem::Journal);
            }
            profiles.push(saved);
        }
        profiles.sort_by_key(Self::label);
        Ok(profiles)
    }
    fn valid_address(&self) -> bool {
        self.port.parse::<u16>().is_ok_and(|p| p != 0)
            && !self.host.is_empty()
            && self.host.len() <= 253
            && !self.user.is_empty()
            && self.user.len() <= 128
            && self
                .host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-_:".contains(&c))
            && self
                .user
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-_@".contains(&c))
    }
}

impl Setup {
    pub fn connect(
        &self,
        state: &Path,
        confirmed: Option<String>,
        mut sites: Vec<Site>,
    ) -> Result<Attempt, Problem> {
        let host = self.host.trim().to_ascii_lowercase();
        let host = host.trim_end_matches('.');
        let port = self.port.parse::<u16>().map_err(|_| Problem::Profile)?;
        let user = self.user.trim();
        if !self.valid_address() || host.is_empty() {
            return Err(Problem::Profile);
        }
        let folder = self
            .folder
            .as_ref()
            .filter(|p| p.is_dir() && p.canonicalize().as_ref().ok() == Some(*p))
            .ok_or(Problem::Profile)?;
        let key = if self.agent {
            None
        } else {
            let path = self.key.as_deref().ok_or(Problem::Profile)?;
            let meta = path
                .symlink_metadata()
                .map_err(|_| Problem::Authentication)?;
            if path.canonicalize().as_deref().ok() != Some(path)
                || !meta.is_file()
                || meta.mode() & 0o077 != 0
                || meta.nlink() != 1
                || meta.len() > 1024 * 1024
            {
                return Err(Problem::Authentication);
            }
            Some(path)
        };
        state_dir(state)?;
        let pin_path = state.join(format!(
            "{:x}.pin",
            Sha256::digest(format!("[{host}]:{port}"))
        ));
        let pin = match read_pin(&pin_path) {
            Ok(pin) => {
                if confirmed.as_ref().is_some_and(|p| p != &pin) {
                    return Err(Problem::HostKey);
                }
                pin
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let Some(pin) = confirmed else {
                    return Ok(Attempt::Verify(Profile::inspect(host, port)?));
                };
                // The next handshake must still match. Never replace a concurrent pin.
                let mut file = io(tempfile::NamedTempFile::new_in(state))?;
                io(file.write_all(pin.as_bytes()))?;
                io(file.as_file().sync_all())?;
                file.persist_noclobber(&pin_path)
                    .map_err(|_| Problem::HostKey)?;
                pin
            }
            Err(_) => return Err(Problem::Journal),
        };
        let profile = Profile::parse(&format!(
            "HostName {host}\nPort {port}\nUser {user}\nFingerprint {pin}"
        ))?;
        let label = format!("{user}@{host}:{port}");
        let mut site = Site::configured(label, profile, key, state, folder)?;
        for saved in Self::saved(state)? {
            if let Some(path) = saved.key {
                site.reserve_key(path);
            }
        }
        let saved = Self {
            host: host.into(),
            user: user.into(),
            port: port.to_string(),
            folder: Some(site.local.clone()),
            agent: self.agent,
            key: key.map(|p| io(p.canonicalize())).transpose()?,
        };
        let previous = sites.iter().position(|s| s.label == site.label);
        sites.push(site);
        Site::protect(&mut sites)?;
        // Keep the old credential protected even after changing authentication.
        if let Some(i) = previous {
            sites.remove(i);
        }
        let view = sites
            .last()
            .ok_or(Problem::Profile)?
            .run(Request::Refresh, Cancel::default())?;
        saved.save(state)?;
        Ok(Attempt::Connected(sites, Box::new(view)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_must_be_a_private_regular_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
        let alias = dir.path().join("link");
        std::os::unix::fs::symlink(file.path(), &alias).unwrap();
        let pin = format!("SHA256:{}", "A".repeat(43));
        fs::write(file.path(), &pin).unwrap();

        let accepted = read_pin(file.path());
        let linked = read_pin(&alias);
        fs::write(file.path(), format!("{pin}\n")).unwrap();

        assert_eq!(accepted.unwrap(), pin);
        assert!(linked.is_err());
        assert!(read_pin(file.path()).is_err());
    }
    #[test]
    fn invalid_form_cannot_create_state() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let setup = Setup {
            host: "127.0.0.1\nPort 2222".into(),
            port: "22".into(),
            user: "guest".into(),
            agent: true,
            folder: Some(dir.path().into()),
            ..Default::default()
        };

        let result = setup.connect(&state, None, vec![]);

        assert!(matches!(result, Err(Problem::Profile)));
        assert!(!state.exists());
    }

    #[test]
    fn restart_update_and_forget_only_profile_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("app");
        let key = dir.path().join("temporary-key");
        fs::write(&key, "synthetic-private-bytes").unwrap();
        let mut data = Setup {
            host: "127.0.0.1".into(),
            port: "22".into(),
            user: "guest".into(),
            agent: false,
            key: Some(key.clone()),
            folder: Some(dir.path().into()),
        };

        data.save(&state).unwrap();
        let entries = Setup::saved(&state).unwrap();
        let path = servers_dir(&state).unwrap().join(data.filename());

        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].key.as_ref(), Some(&key));
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o077, 0);
        assert!(
            !fs::read_to_string(&path)
                .unwrap()
                .contains("synthetic-private-bytes")
        );
        data.agent = true;
        data.key = None;
        data.save(&state).unwrap();
        data.port = "2222".into();
        data.save(&state).unwrap();
        let updated = Setup::saved(&state).unwrap();
        assert_eq!(updated.len(), 2);
        assert!(updated.iter().all(|s| s.agent && s.key.is_none()));
        data.forget(&state).unwrap();
        assert_eq!(Setup::saved(&state).unwrap().len(), 1);
        assert!(key.exists());
        fs::write(&path, "{").unwrap();
        assert!(matches!(Setup::saved(&state), Err(Problem::Journal)));
    }

    #[test]
    fn replaced_ancestor_blocks_saved_paths_before_handshake() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        let parent = base.join("original");
        let target = base.join("moved");
        let key = parent.join("test-key");
        let state = base.join("state");
        fs::create_dir(&parent).unwrap();
        fs::write(&key, "synthetic").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).unwrap();
        let mut data = Setup {
            host: "127.0.0.1".into(),
            port: "22".into(),
            user: "guest".into(),
            agent: false,
            key: Some(key),
            folder: Some(parent.clone()),
        };
        data.save(&state).unwrap();
        fs::rename(&parent, &target).unwrap();
        std::os::unix::fs::symlink(&target, &parent).unwrap();

        let stored = Setup::saved(&state).unwrap().pop().unwrap();
        let moved_folder = stored.connect(&state, None, vec![]);
        data.folder = Some(base);
        let moved_key = data.connect(&state, None, vec![]);

        assert!(matches!(moved_folder, Err(Problem::Profile)));
        assert!(matches!(moved_key, Err(Problem::Authentication)));
    }
}
