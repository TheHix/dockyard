//! Expand a selection before creating any destinations. Each entry is relative
//! to the two pinned roots. Recheck both parent chains on resume.
use crate::{
    BatchItem, Cancel, Direction, ErrorCode, MAX, Name, PrivateFiles, Problem, Result, Studio, io,
    local,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
};

pub struct Selection<'a> {
    pub paths: &'a [PathBuf],
    pub expected_directory: Option<bool>,
}
const LIMIT: usize = 10_000;
const DEPTH: usize = 64;

#[derive(Clone, Debug)]
pub enum Progress {
    Scanning(usize),
    Copying {
        index: usize,
        total: usize,
        path: PathBuf,
        bytes: usize,
        size: u64,
    },
}

pub(crate) struct Entry {
    pub folder: PathBuf,
    pub relative: PathBuf,
    pub name: Name,
    pub directory: bool,
    pub digest: Option<Vec<u8>>,
}

#[derive(PartialEq)]
enum Kind {
    Directory,
    File,
    Other,
    Missing,
}

fn local_kind(path: &Path) -> Result<Kind> {
    match path.symlink_metadata() {
        Ok(m) if m.is_dir() => Ok(Kind::Directory),
        Ok(m) if m.is_file() => Ok(Kind::File),
        Ok(_) => Ok(Kind::Other),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Kind::Missing),
        Err(_) => Err(Problem::Io),
    }
}
pub(crate) fn relative(raw: &str) -> Result<PathBuf> {
    let mut result = PathBuf::new();
    if !raw.is_empty() {
        for piece in raw.split('/') {
            let name = Name::parse(piece)?;
            if piece.eq_ignore_ascii_case(".ssh") {
                return Err(Problem::Name);
            }
            result.push(name.as_str())
        }
    }
    Ok(result)
}
impl Studio {
    fn kind(&self, path: &Path) -> Result<Kind> {
        match self.sftp.lstat(path) {
            Ok(m) if m.is_dir() => Ok(Kind::Directory),
            Ok(m) if m.is_file() => Ok(Kind::File),
            Ok(_) => Ok(Kind::Other),
            Err(e) if e.code() == ErrorCode::SFTP(2) => Ok(Kind::Missing),
            Err(_) => Err(Problem::Io),
        }
    }
    pub(crate) fn safe_dir(&self, path: &Path) -> Result<()> {
        let m = io(self.sftp.lstat(path))?;
        if !m.is_dir()
            || m.perm.is_none_or(|p| p & 0o022 != 0)
            || io(self.sftp.realpath(path))? != path
        {
            return Err(Problem::Name);
        }
        Ok(())
    }
    pub(crate) fn scoped(&self, parent: &Path) -> Self {
        let mut next = self.clone();
        if !parent.as_os_str().is_empty() {
            next.root.push(parent);
        }
        next.scope = format!("{:?}", (&self.identity.0, &self.identity.1, &next.root));
        next
    }
    pub(crate) fn scan(
        &self,
        private: &PrivateFiles,
        direction: Direction,
        selection: Selection,
        cancel: &Cancel,
        progress: &mut impl FnMut(Progress),
    ) -> Result<(Vec<Entry>, usize)> {
        let upload = direction == Direction::Upload;
        let mut entries = Vec::new();
        let mut skipped = 0;
        let mut stack = Vec::new();
        for path in selection.paths.iter().rev() {
            let folder = super::batch::absolute(path.parent().ok_or(Problem::Name)?)?;
            let name = Name::parse(
                path.file_name()
                    .and_then(|n| n.to_str())
                    .ok_or(Problem::Name)?,
            )?;
            stack.push((folder, PathBuf::new(), name));
        }
        while let Some((folder, parent, name)) = stack.pop() {
            if cancel.requested() {
                return Err(Problem::Io);
            }
            let count = entries.len() + skipped + 1;
            if count > LIMIT || parent.components().count() >= DEPTH {
                return Err(Problem::Full);
            }
            progress(Progress::Scanning(count));
            let rel = parent.join(name.as_str());
            let path = folder.join(&rel);
            let server = self.root.join(&rel);
            let top = parent.as_os_str().is_empty();
            if private.reserved(&path) {
                if top {
                    return Err(Problem::Name);
                }
                skipped += 1;
                continue;
            }
            let kind = if upload {
                if io(path.parent().ok_or(Problem::Name)?.canonicalize())?
                    != path.parent().ok_or(Problem::Name)?
                {
                    return Err(Problem::Conflict);
                }
                local_kind(&path)?
            } else {
                self.kind(&server)?
            };
            if top
                && selection
                    .expected_directory
                    .is_some_and(|expected| expected != (kind == Kind::Directory))
            {
                return Err(Problem::Conflict);
            }
            let mut digest = None;
            match kind {
                Kind::Directory => {
                    let mut children = Vec::new();
                    let mut add = |value: &std::ffi::OsStr| -> Result<()> {
                        if cancel.requested() {
                            return Err(Problem::Io);
                        }
                        if entries.len() + stack.len() + children.len() + skipped + 1 >= LIMIT {
                            return Err(Problem::Full);
                        }
                        if let Some(n) = value.to_str().and_then(|s| Name::parse(s).ok()) {
                            children.push(n)
                        } else {
                            skipped += 1
                        }
                        Ok(())
                    };
                    if upload {
                        for child in io(fs::read_dir(&path))? {
                            add(&io(child)?.file_name())?
                        }
                    } else {
                        self.safe_dir(&server)?;
                        let mut dir = io(self.sftp.opendir(&server))?;
                        loop {
                            if cancel.requested() {
                                return Err(Problem::Io);
                            }
                            match dir.readdir() {
                                Ok((p, _)) if p == Path::new(".") || p.as_os_str() == ".." => {
                                    continue;
                                }
                                Ok((p, _)) => add(p.as_os_str())?,
                                Err(e) if e.code() == ErrorCode::Session(-16) => break,
                                Err(_) => return Err(Problem::Io),
                            }
                        }
                    }
                    children.sort_by(|a, b| b.as_str().cmp(a.as_str()));
                    for child in children {
                        stack.push((folder.clone(), rel.clone(), child));
                    }
                }
                Kind::File if upload => {
                    match private.check(&path) {
                        Err(Problem::Name) if !top => {
                            skipped += 1;
                            continue;
                        }
                        other => other?,
                    }
                    let data = local(path.parent().ok_or(Problem::Name)?, &name, cancel)?;
                    digest = Some(Sha256::digest(data).to_vec());
                }
                Kind::File => {
                    if io(self.sftp.lstat(&server))?
                        .size
                        .is_some_and(|size| size > MAX)
                    {
                        return Err(Problem::Unsupported);
                    }
                }
                Kind::Other if !top => {
                    skipped += 1;
                    continue;
                }
                _ => return Err(Problem::Name),
            }
            entries.push(Entry {
                folder,
                relative: parent,
                name,
                directory: kind == Kind::Directory,
                digest,
            });
        }
        Ok((entries, skipped))
    }

    // None means a destination component is occupied by a non-directory.
    pub(crate) fn parents(&self, item: &BatchItem, private: &PrivateFiles) -> Result<Option<Self>> {
        let mut local = item.folder.clone();
        let mut remote = self.root.clone();
        if private.reserved(&item.local_path()) || io(local.canonicalize())? != local {
            return Err(Problem::Conflict);
        }
        for part in item.relative.iter() {
            local.push(part);
            remote.push(part);
            let left = local_kind(&local)?;
            let right = self.kind(&remote)?;
            let (src, dest) = if item.direction == Direction::Upload {
                (left, right)
            } else {
                (right, left)
            };
            if src != Kind::Directory || dest == Kind::Missing {
                return Err(Problem::Conflict);
            }
            if dest != Kind::Directory {
                return Ok(None);
            }
            if io(local.canonicalize())? != local {
                return Err(Problem::Conflict);
            }
            self.safe_dir(&remote)?;
        }
        Ok(Some(self.scoped(&item.relative)))
    }
    pub(crate) fn directory(&self, item: &BatchItem) -> Result<bool> {
        let local = item.local_path();
        let remote = self.root.join(item.name.as_str());
        if item.direction == Direction::Upload {
            if local_kind(&local)? != Kind::Directory {
                return Err(Problem::Conflict);
            }
            match self.kind(&remote)? {
                Kind::Directory => (),
                Kind::Missing => io(self.sftp.mkdir(&remote, 0o700))?,
                _ => return Ok(false),
            }
            self.safe_dir(&remote)?;
        } else {
            self.safe_dir(&remote)?;
            match local_kind(&local)? {
                Kind::Directory => (),
                Kind::Missing => io(fs::DirBuilder::new().mode(0o700).create(&local))?,
                _ => return Ok(false),
            }
            if io(local.canonicalize())? != local {
                return Err(Problem::Conflict);
            }
        }
        Ok(true)
    }
}

#[test]
fn validate_saved_parents() {
    let invalid = ["/etc", "a/../b", "a/.", "a//b", "a/.SSH", "a/"];

    let checked = invalid.map(relative);

    assert!(checked.iter().all(Result::is_err));
    assert_eq!(relative("Trip/Day 1").unwrap(), Path::new("Trip/Day 1"));
}
