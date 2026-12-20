//! Commit a complete file without deleting or truncating the last good copy.
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// Stage on the destination filesystem. Only replace the target once all writes
/// have succeeded. On failure remove only a temporary file we created ourselves.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "expected a file path"))?;
    loop {
        let id = SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let mut name = file_name.to_owned();
        name.push(format!(".tmp-{}-{id}", std::process::id()));
        let staged = path.with_file_name(name);
        let mut file = match OpenOptions::new().create_new(true).write(true).open(&staged) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let written = file.write_all(bytes).and_then(|_| file.sync_all());
        drop(file);
        let committed = written.and_then(|_| fs::rename(&staged, path));
        if committed.is_err() {
            let _ = fs::remove_file(&staged);
        }
        return committed;
    }
}
