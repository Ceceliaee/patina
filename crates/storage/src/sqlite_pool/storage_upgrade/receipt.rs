use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    database: [u64; 3],
    snapshot: [u64; 3],
    name: String,
    digest: [u8; 32],
}

fn invalid() -> io::Error {
    io::Error::other("cannot confirm upgrade snapshot ownership")
}

fn file_digest(file: &mut File) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    io::copy(file, &mut hash)?;
    Ok(hash.finalize().into())
}

#[cfg(windows)]
fn identity(file: &File) -> io::Result<[u64; 3]> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION},
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The file owns the handle throughout the call.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }?;
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    if index == 0 {
        return Err(invalid());
    }
    Ok([
        info.dwVolumeSerialNumber.into(),
        index,
        (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
            | u64::from(info.ftCreationTime.dwLowDateTime),
    ])
}

#[cfg(unix)]
fn identity(file: &File) -> io::Result<[u64; 3]> {
    use std::os::unix::fs::MetadataExt;
    let m = file.metadata()?;
    Ok([m.dev(), m.ino(), 0])
}

fn marker(db: &Path, key: &str) -> io::Result<PathBuf> {
    if key.len() != 64 || !key.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    Ok(db.with_file_name(format!(".patina-storage-upgrade-{key}.json")))
}

pub(super) fn register(db: &Path, snapshot: &Path, mut file: File) -> io::Result<String> {
    let receipt = Receipt {
        database: identity(&File::open(db)?)?,
        snapshot: identity(&file)?,
        name: snapshot
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(invalid)?
            .into(),
        digest: file_digest(&mut file)?,
    };
    let bytes = serde_json::to_vec(&receipt)?;
    let key = format!("{:x}", Sha256::digest(&bytes));
    let path = marker(db, &key)?;
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(invalid)?)?;
    temp.write_all(&bytes)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(path)?;
    Ok(key)
}

struct Guard {
    file: File,
    #[cfg(unix)]
    path: PathBuf,
}

impl Guard {
    fn open(path: &Path) -> io::Result<Self> {
        if !fs::symlink_metadata(path)?.is_file() {
            return Err(invalid());
        }
        let mut options = File::options();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows::Win32::Storage::FileSystem::{
                DELETE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_SHARE_READ,
            };
            options
                .access_mode(FILE_GENERIC_READ.0 | DELETE.0)
                .share_mode(FILE_SHARE_READ.0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
        }
        let file = options.open(path)?;
        if !file.metadata()?.is_file() {
            return Err(invalid());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
            if file.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
                return Err(invalid());
            }
        }
        Ok(Self {
            file,
            #[cfg(unix)]
            path: path.to_owned(),
        })
    }

    fn unlink(self) -> io::Result<()> {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows::Win32::{
                Foundation::HANDLE,
                Storage::FileSystem::{
                    FileDispositionInfo, SetFileInformationByHandle, FILE_DISPOSITION_INFO,
                },
            };
            let flag = FILE_DISPOSITION_INFO { DeleteFile: true };
            // Disposition applies to the same handle whose identity and contents were checked.
            unsafe {
                SetFileInformationByHandle(
                    HANDLE(self.file.as_raw_handle()),
                    FileDispositionInfo,
                    (&raw const flag).cast(),
                    std::mem::size_of_val(&flag) as u32,
                )
            }?;
        }
        #[cfg(unix)]
        {
            if identity(&File::open(&self.path)?)? != identity(&self.file)? {
                return Err(invalid());
            }
            fs::remove_file(&self.path)?;
        }
        Ok(())
    }
}

pub(super) struct OwnedSnapshot {
    proof: Guard,
    target: Guard,
}

impl OwnedSnapshot {
    pub(super) fn retire(self) -> io::Result<()> {
        self.proof.unlink()?;
        self.target.unlink()
    }
}

pub(super) fn prepare(db: &Path, key: &str) -> io::Result<Option<OwnedSnapshot>> {
    let mut proof = match Guard::open(&marker(db, key)?) {
        Ok(proof) => proof,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    (&mut proof.file).take(4097).read_to_end(&mut bytes)?;
    if bytes.len() > 4096 || format!("{:x}", Sha256::digest(&bytes)) != key {
        return Err(invalid());
    }
    let r: Receipt = serde_json::from_slice(&bytes)?;
    let token = r
        .name
        .strip_prefix("pre-storage-upgrade-")
        .and_then(|n| n.strip_suffix(".sqlite"))
        .ok_or_else(invalid)?;
    if token.is_empty() || !token.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return Err(invalid());
    }
    if identity(&File::open(db)?)? != r.database {
        return Ok(None);
    }
    let path = db.with_file_name(&r.name);
    let mut target = Guard::open(&path)?;
    if identity(&target.file)? != r.snapshot || file_digest(&mut target.file)? != r.digest {
        return Err(invalid());
    }
    for ext in ["-wal", "-shm", "-journal"] {
        match fs::symlink_metadata(db.with_file_name(format!("{}{ext}", r.name))) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            _ => return Err(invalid()),
        }
    }
    Ok(Some(OwnedSnapshot { proof, target }))
}
