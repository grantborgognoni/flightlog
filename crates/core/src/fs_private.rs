//! Files and directories readable only by their owner on Unix. Other
//! platforms use the default permissions.

use std::io::Write;
use std::path::Path;

/// Writes `contents` to `path`, replacing it, readable only by the owner.
/// An existing file is tightened too.
pub fn write(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        opts.mode(0o600);
        let mut file = opts.open(path)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        file.write_all(contents)
    }
    #[cfg(not(unix))]
    {
        opts.open(path)?.write_all(contents)
    }
}

/// Creates `dir` and its missing parents. A directory it creates is
/// readable only by the owner.
pub(crate) fn create_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(dir)
    }
}

/// Makes `dir` readable only by the owner when it holds nothing but the
/// database `db` and its side files. A directory that holds other files was
/// chosen by the user, so it keeps its mode.
pub(crate) fn tighten_db_dir(dir: &Path, db: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let Some(name) = db.file_name() else {
            return Ok(());
        };
        let name = name.to_string_lossy();
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?.file_name();
            let entry = entry.to_string_lossy();
            if !matches!(
                entry.strip_prefix(&*name),
                Some("" | "-wal" | "-shm" | "-journal")
            ) {
                return Ok(());
            }
        }
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    {
        let _ = (dir, db);
        Ok(())
    }
}

/// Creates `path`, readable only by the owner, if it is missing. An
/// existing file is never opened: closing any handle to a database file
/// drops every SQLite lock the process holds on it.
pub(crate) fn make_private(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
        {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => Err(e),
            _ => Ok(()),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn write_replaces_the_file_and_tightens_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.json");
        std::fs::write(&path, "old and longer").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        write(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
