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

#[derive(Clone, Default)]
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
fn read_pin(path: &Path) -> io::Result<String> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.nlink() != 1 || meta.mode() & 0o077 != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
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
        if port == 0
            || host.is_empty()
            || host.len() > 253
            || user.is_empty()
            || user.len() > 128
            || !host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-_:".contains(&c))
            || !user
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-_@".contains(&c))
        {
            return Err(Problem::Profile);
        }
        let folder = self
            .folder
            .as_ref()
            .filter(|p| p.is_dir())
            .ok_or(Problem::Profile)?;
        let key = if self.agent {
            None
        } else {
            let path = self.key.as_deref().ok_or(Problem::Profile)?;
            let meta = path
                .symlink_metadata()
                .map_err(|_| Problem::Authentication)?;
            if !meta.is_file()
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
        let site = Site::configured(label, profile, key, state, folder)?;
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
}
