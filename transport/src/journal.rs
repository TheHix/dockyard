use super::Result;
use dockyard_core::{Name, Problem};
use rusqlite::{Connection, params};
use std::{fs::File, path::Path};

pub struct Journal {
    db: Connection,
    _lease: File,
}
fn db<T>(r: rusqlite::Result<T>) -> Result<T> {
    r.map_err(|_| Problem::Journal)
}
impl Journal {
    /// Use one private, application-owned state directory on a local disk.
    pub fn open(dir: &Path) -> Result<Self> {
        let mut options = File::options();
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            let meta = dir.symlink_metadata().map_err(|_| Problem::Journal)?;
            if !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
                return Err(Problem::Journal);
            }
            options.custom_flags(libc::O_NOFOLLOW).mode(0o600);
        }
        // macOS may alias /var. Resolve ancestors only after rejecting a linked state directory.
        let dir = dir.canonicalize().map_err(|_| Problem::Journal)?;
        let file = dir.join("jobs.sqlite3");
        let lease = options
            .create(true)
            .truncate(false)
            .write(true)
            .read(true)
            .open(dir.join("owner.lock"))
            .map_err(|_| Problem::Journal)?;
        lease.try_lock().map_err(|_| Problem::Journal)?;
        let mut conn = db(Connection::open_with_flags(
            file,
            rusqlite::OpenFlags::default() | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        ))?;
        let tx = db(conn.transaction())?;
        let version: i64 = db(tx.query_row("PRAGMA user_version", [], |row| row.get(0)))?;
        match version {
            0=>db(tx.execute_batch(
                "CREATE TABLE jobs(id INTEGER PRIMARY KEY, destination TEXT NOT NULL, digest BLOB NOT NULL, phase TEXT NOT NULL);
                 CREATE UNIQUE INDEX active ON jobs(destination) WHERE phase IN ('pending','staging');
                 PRAGMA user_version=1;"
            ))?,
            1=>(),
            _=>return Err(Problem::Journal),
        }
        // Only a pending operation may have crossed the publication boundary.
        db(tx.execute(
            "UPDATE jobs SET phase='interrupted' WHERE phase='staging'",
            [],
        ))?;
        db(tx.commit())?;
        Ok(Self {
            db: conn,
            _lease: lease,
        })
    }
    pub(crate) fn begin(&self, key: &str, digest: &[u8]) -> Result<i64> {
        let changed = db(self.db.execute(
            "INSERT INTO jobs(destination,digest,phase) VALUES (?1,?2,'staging') ON CONFLICT DO NOTHING",
            params![key,digest],
        ))?;
        if changed == 0 {
            return Err(Problem::RetryBlocked);
        }
        Ok(self.db.last_insert_rowid())
    }
    pub(crate) fn mark(&self, id: i64, phase: &str) -> Result<()> {
        db(self
            .db
            .execute("UPDATE jobs SET phase=?1 WHERE id=?2", params![phase, id]))?;
        Ok(())
    }
    pub(crate) fn reconcile(&self, key: &str, actual: &[u8]) -> Result<()> {
        let changed=db(self.db.execute("UPDATE jobs SET phase='verified' WHERE destination=?1 AND digest=?2 AND phase='pending'",params![key,actual]))?;
        if changed == 1 {
            Ok(())
        } else {
            Err(Problem::Conflict)
        }
    }
}
pub(crate) fn local_key(dir: &Path, name: &Name) -> Result<String> {
    let path = dir
        .canonicalize()
        .map_err(|_| Problem::Io)?
        .join(name.as_str());
    Ok(format!("local:{}", path.to_str().ok_or(Problem::Name)?))
}
#[test]
fn pending_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let journal = Journal::open(dir.path()).unwrap();
    assert!(Journal::open(dir.path()).is_err());
    let id = journal.begin("file", b"data").unwrap();
    assert_eq!(
        journal.begin("file", b"concurrent"),
        Err(Problem::RetryBlocked)
    );
    journal.mark(id, "pending").unwrap();
    drop(journal);

    let resumed = Journal::open(dir.path()).unwrap();

    assert_eq!(resumed.begin("file", b"new"), Err(Problem::RetryBlocked));
    assert_eq!(resumed.reconcile("file", b"other"), Err(Problem::Conflict));
    resumed.reconcile("file", b"data").unwrap();
    assert_ne!(resumed.begin("file", b"new").unwrap(), id);
}

#[cfg(all(test, unix))]
#[test]
fn allow_aliased_ancestor_but_refuse_linked_database() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let root = tempfile::tempdir().unwrap();
    let real = root.path().join("real");
    let alias = root.path().join("alias");
    let state = real.join("state");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o700)).unwrap();
    symlink(&real, &alias).unwrap();

    let opened = Journal::open(&alias.join("state"));

    assert!(opened.is_ok());
    drop(opened);
    let file = state.join("jobs.sqlite3");
    let other = real.join("other");
    std::fs::rename(&file, &other).unwrap();
    symlink(&other, &file).unwrap();
    assert!(Journal::open(&state).is_err());
}
