use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// The profile lock excludes other Patina hosts. Also exclude an external writable
/// SQLite handle on Windows until the new location has been committed.
pub(super) struct MigrationSource {
    pub database: PathBuf,
    original: fs::File,
    private: Option<tempfile::TempDir>,
}

fn read_guard(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
        options.share_mode(FILE_SHARE_READ.0);
    }
    options.open(path)
}

fn copy_into(mut input: &fs::File, target: &Path) -> io::Result<()> {
    io::copy(&mut input, &mut fs::File::create_new(target)?)?;
    Ok(())
}

impl MigrationSource {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        let original = read_guard(path)?;
        let mut sidecars = Vec::new();
        for name in ["patina.db-journal", "patina.db-wal"] {
            match read_guard(&path.with_file_name(name)) {
                Ok(file) => sidecars.push((name, file)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        let (database, private) = if sidecars.is_empty() {
            (path.to_owned(), None)
        } else {
            // SQLite rebuilds the transient WAL index from the WAL in this directory.
            let scratch = tempfile::tempdir()?;
            let database = scratch.path().join("patina.db");
            copy_into(&original, &database)?;
            for (name, file) in sidecars {
                copy_into(&file, &scratch.path().join(name))?;
            }
            (database, Some(scratch))
        };
        Ok(Self {
            database,
            original,
            private,
        })
    }

    pub(super) fn is_private_copy(&self) -> bool {
        self.private.is_some()
    }

    pub(super) fn retire(self) {
        if self.private.is_some() {
            // Preserve the complete crash-recovery set at its old location.
            return;
        }
        #[cfg(windows)]
        retirement::retire(self.original);
        #[cfg(not(windows))]
        drop(self.original);
    }
}

#[cfg(windows)]
pub(super) mod retirement {
    use std::fs::File;
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            ReOpenFile, DELETE, FILE_ACCESS_RIGHTS, FILE_FLAGS_AND_ATTRIBUTES,
            FILE_FLAG_DELETE_ON_CLOSE, FILE_GENERIC_READ, FILE_SHARE_DELETE, FILE_SHARE_READ,
        },
    };
    fn reopen(
        file: &File,
        access: FILE_ACCESS_RIGHTS,
        flags: FILE_FLAGS_AND_ATTRIBUTES,
    ) -> windows::core::Result<File> {
        // The input is borrowed for the whole call. ReOpenFile returns a separately owned handle.
        unsafe {
            let reopened = ReOpenFile(
                HANDLE(file.as_raw_handle()),
                access.0,
                FILE_SHARE_READ | FILE_SHARE_DELETE,
                flags,
            )?;
            Ok(File::from_raw_handle(reopened.0))
        }
    }

    pub(in crate::location) fn prepare(
        original: File,
        flags: FILE_FLAGS_AND_ATTRIBUTES,
    ) -> windows::core::Result<File> {
        // The intermediate handle excludes writers while permitting final disposition.
        let held = reopen(
            &original,
            FILE_GENERIC_READ,
            FILE_FLAGS_AND_ATTRIBUTES::default(),
        )?;
        drop(original);
        reopen(&held, DELETE, flags)
    }

    pub(super) fn retire(original: File) {
        drop(prepare(original, FILE_FLAG_DELETE_ON_CLOSE));
    }

    #[test]
    fn cleanup_follows_the_guarded_file_when_its_path_is_reused() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("patina.db");
        let renamed = temp.path().join("old.db");
        std::fs::write(&path, b"old").unwrap();
        let original = super::read_guard(&path).unwrap();
        let held = reopen(
            &original,
            FILE_GENERIC_READ,
            FILE_FLAGS_AND_ATTRIBUTES::default(),
        )
        .unwrap();
        drop(original);
        assert!(File::options().write(true).open(&path).is_err());
        std::fs::rename(&path, &renamed).unwrap();
        std::fs::write(&path, b"new owner").unwrap();
        drop(reopen(&held, DELETE, FILE_FLAG_DELETE_ON_CLOSE).unwrap());
        drop(held);
        assert!(!renamed.exists());
        assert_eq!(std::fs::read(path).unwrap(), b"new owner");
    }
}
