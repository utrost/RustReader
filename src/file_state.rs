use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
};

fn path_key(path: &Path) -> String {
    format!("{:x}", Sha256::digest(path.as_os_str().as_encoded_bytes()))
}

// This fingerprint is used only while editing or following an explicit filename change.
// It survives a same-directory rename and distinguishes a later occupant of the old path.
pub fn identity(file: &File) -> io::Result<String> {
    let meta = file.metadata()?;
    let mut key = Sha256::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        key.update(meta.dev().to_le_bytes());
        key.update(meta.ino().to_le_bytes());
    }
    #[cfg(windows)]
    {
        use std::{mem::MaybeUninit, os::windows::io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let mut info = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        // Windows supplies the volume and stable file index for this live handle.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let info = unsafe { info.assume_init() };
        key.update(info.dwVolumeSerialNumber.to_le_bytes());
        key.update(info.nFileIndexHigh.to_le_bytes());
        key.update(info.nFileIndexLow.to_le_bytes());
    }
    #[cfg(unix)]
    if let Some(time) = meta
        .created()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
    {
        key.update(time.as_nanos().to_le_bytes());
    }
    key.update(meta.len().to_le_bytes());
    let mut input = file.try_clone()?;
    let saved = input.stream_position()?;
    let result = (|| {
        let mut buf = [0; 4096];
        for offset in [0, meta.len().saturating_sub(4096)] {
            input.seek(io::SeekFrom::Start(offset))?;
            let n = (meta.len() - offset).min(buf.len() as u64) as usize;
            input.read_exact(&mut buf[..n])?;
            key.update(&buf[..n]);
        }
        Ok(format!("{:x}", key.finalize()))
    })();
    input.seek(io::SeekFrom::Start(saved))?;
    result
}

#[derive(Serialize, Deserialize)]
struct Link {
    files: Vec<String>,
    state: String,
    fallback: String,
}
fn link_path(dir: &Path, path: &Path) -> PathBuf {
    dir.join("renamed").join(path_key(path))
}
fn key_ok(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}
fn read_link(dir: &Path, path: &Path) -> Option<Link> {
    serde_json::from_slice::<Link>(&fs::read(link_path(dir, path)).ok()?)
        .ok()
        .filter(|l| key_ok(&l.state) && key_ok(&l.fallback))
}
pub fn position(dir: &Path, path: &Path) -> PathBuf {
    let key = if let Some(link) = read_link(dir, path) {
        if File::open(path)
            .and_then(|f| identity(&f))
            .is_ok_and(|id| link.files.contains(&id))
        {
            link.state
        } else {
            link.fallback
        }
    } else {
        path_key(path)
    };
    dir.join(format!("{key}.json"))
}
fn write_link(dir: &Path, path: &Path, files: Vec<String>, state: &str) -> io::Result<()> {
    let dest = link_path(dir, path);
    let links = dest.parent().unwrap();
    fs::create_dir_all(links)?;
    let fallback = match read_link(dir, path) {
        Some(prior) if prior.state == state => prior.fallback,
        _ => format!(
            "{:x}",
            Sha256::digest(format!("vacated:{}:{state}:{}", path_key(path), files[0]))
        ),
    };
    let mut tmp = tempfile::NamedTempFile::new_in(links)?;
    serde_json::to_writer(
        &mut tmp,
        &Link {
            files,
            state: state.into(),
            fallback,
        },
    )?;
    tmp.flush()?;
    tmp.as_file().sync_all()?;
    tmp.persist(dest)?;
    Ok(())
}
pub fn lock(position: &Path) -> io::Result<File> {
    let dir = position
        .parent()
        .ok_or_else(|| io::Error::other("Missing reading-state directory"))?;
    fs::create_dir_all(dir)?;
    let f = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("metadata-edits.lock"))?;
    f.lock()?;
    Ok(f)
}
pub fn update_identity(path: &Path, position: &Path, old: &str, new: &str) -> io::Result<()> {
    let dir = position.parent().unwrap();
    // Ordinary edits keep the legacy path key and need no routing record.
    if read_link(dir, path).is_some() {
        write_link(
            dir,
            path,
            vec![old.into(), new.into()],
            position.file_stem().unwrap().to_str().unwrap(),
        )?;
    }
    Ok(())
}
pub fn rename(source: &Path, destination: &Path, state: &Path, opened: &str) -> io::Result<()> {
    if source.parent() != destination.parent() {
        return Err(io::Error::other("Choose a filename in the current folder"));
    }
    let _lock = lock(state)?;
    if destination.try_exists()? {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "A file already has the proposed name.",
        ));
    }
    let id = identity(&File::open(source)?)?;
    if id != opened {
        return Err(io::Error::other(
            "The file changed. Reopen the metadata editor.",
        ));
    }
    let dir = state.parent().unwrap();
    let key = state.file_stem().unwrap().to_str().unwrap();
    // Prepare both routes before touching the directory entry. Existing windows keep
    // using the same position and annotation files throughout the move.
    write_link(dir, source, vec![id.clone()], key)?;
    write_link(dir, destination, vec![id], key)?;
    rename_new(source, destination)
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn rename_new(source: &Path, destination: &Path) -> io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    renameat_with(CWD, source, CWD, destination, RenameFlags::NOREPLACE).map_err(Into::into)
}
#[cfg(windows)]
fn rename_new(source: &Path, destination: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(old: *const u16, new: *const u16) -> i32;
    }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (a, b) = (wide(source), wide(destination));
    // Both UTF-16 paths are terminated and live through the call. MoveFileW refuses an existing target.
    if unsafe { MoveFileW(a.as_ptr(), b.as_ptr()) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rename_preserves_state_and_separates_reused_filenames() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("positions");
        let a = d.path().join("a.epub");
        let b = d.path().join("b.epub");
        let c = d.path().join("c.epub");
        fs::write(&a, b"first").unwrap();
        let state = position(&dir, &a);
        let id = identity(&File::open(&a).unwrap()).unwrap();
        rename(&a, &b, &state, &id).unwrap();
        assert_eq!(position(&dir, &b), state);
        fs::write(&a, b"replacement").unwrap();
        assert_ne!(position(&dir, &a), state);
        assert!(rename(&b, &a, &state, &id).is_err());
        assert_eq!(fs::read(&a).unwrap(), b"replacement");
        rename(&b, &c, &state, &id).unwrap();
        assert_eq!(position(&dir, &c), state);
        let replacement_state = position(&dir, &a);
        let replacement_id = identity(&File::open(&a).unwrap()).unwrap();
        rename(&a, &b, &replacement_state, &replacement_id).unwrap();
        fs::write(&a, b"third book").unwrap();
        let third_state = position(&dir, &a);
        assert_ne!(third_state, state);
        assert_ne!(third_state, replacement_state);
        assert_eq!(position(&dir, &b), replacement_state);
        assert_eq!(position(&dir, &c), state);
    }
}
