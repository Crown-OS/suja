use crate::Error;
use rusqlite::{Connection, OpenFlags, params};
use std::fs::{DirBuilder, File, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

pub(crate) struct Journal {
    pub(crate) db: Connection,
    _lock: File,
}

impl Journal {
    pub(crate) fn open(dir: &Path) -> Result<Self, Error> {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        let metadata = dir.symlink_metadata()?;
        if metadata.uid() != rustix::process::geteuid().as_raw()
            || !metadata.is_dir()
            || metadata.mode() & 0o077 != 0
        {
            return Err(Error::Unsafe);
        }
        let path = dir.join("operations.db");
        if path.is_symlink() {
            return Err(Error::Unsafe);
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .open(&path)?;
        let stat = file.metadata()?;
        if stat.nlink() != 1
            || !stat.is_file()
            || stat.mode() & 0o077 != 0
            || stat.uid() != metadata.uid()
        {
            return Err(Error::Unsafe);
        }
        file.try_lock().map_err(|_| Error::Unsafe)?;
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        let mode: String = db.query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))?;
        if mode != "wal" {
            return Err(Error::Unsafe);
        }
        db.execute_batch(
            "PRAGMA synchronous=FULL;
            PRAGMA trusted_schema=OFF;
            CREATE TABLE IF NOT EXISTS operations(
              id BLOB PRIMARY KEY, status TEXT NOT NULL, expires INTEGER NOT NULL
            ) STRICT;
            DELETE FROM operations WHERE status!='pending' AND expires<=unixepoch();",
        )?;
        Ok(Self { db, _lock: file })
    }

    pub(crate) fn recover(&self) -> Result<bool, Error> {
        Ok(self.db.execute("UPDATE operations SET status='unknown',expires=unixepoch()+86400 WHERE status='pending'",[])? > 0)
    }

    pub(crate) fn reserve(&self) -> Result<Vec<u8>, Error> {
        let id: Vec<u8> = self
            .db
            .query_row("SELECT randomblob(16)", [], |row| row.get(0))?;
        self.db.execute(
            "INSERT INTO operations VALUES (?1,'pending',unixepoch()+86400)",
            [&id],
        )?;
        Ok(id)
    }

    pub(crate) fn finish(&self, id: &[u8], status: &str) -> Result<(), Error> {
        if self.db.execute(
            "UPDATE operations SET status=?2 WHERE id=?1 AND status='pending'",
            params![id, status],
        )? != 1
        {
            return Err(Error::Unsafe);
        }
        Ok(())
    }
}
