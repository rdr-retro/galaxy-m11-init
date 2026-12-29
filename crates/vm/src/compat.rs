//! Cross-platform shims for the few POSIX-only APIs the Android runtime uses.
//!
//! On `unix` (Linux and macOS) every helper delegates to the std Unix API, so
//! behaviour is byte-for-byte what it was. On `windows` it provides a
//! Windows-equivalent (or a documented approximation, where Windows genuinely
//! lacks the concept, e.g. Unix mode bits). The webview engine itself (`web.rs`)
//! is pure std and does not use any of this.

use std::fs::{File, Metadata, OpenOptions, Permissions};

/// Unix permission bits on `Permissions`.
/// unix: the real mode. windows: approximated from the read-only flag
/// (Windows has no Unix mode bits; the webview engine does not use these).
pub trait PermExt {
    fn mode(&self) -> u32;
    fn set_mode(&mut self, mode: u32);
}

#[cfg(unix)]
impl PermExt for Permissions {
    fn mode(&self) -> u32 {
        std::os::unix::fs::PermissionsExt::mode(self)
    }
    fn set_mode(&mut self, mode: u32) {
        std::os::unix::fs::PermissionsExt::set_mode(self, mode);
    }
}

#[cfg(windows)]
impl PermExt for Permissions {
    fn mode(&self) -> u32 {
        if self.readonly() {
            0o444
        } else {
            0o777
        }
    }
    fn set_mode(&mut self, mode: u32) {
        let readonly = (mode & 0o222) == 0;
        let _ = self.set_readonly(readonly);
    }
}

/// `OpenOptions::mode` builder. unix: applies the mode. windows: no-op
/// (Windows ACLs; the webview engine does not rely on the mode).
pub trait OpenOptionsModeExt {
    fn mode_opt(&mut self, mode: u32) -> &mut Self;
}

#[cfg(unix)]
impl OpenOptionsModeExt for OpenOptions {
    fn mode_opt(&mut self, mode: u32) -> &mut Self {
        use std::os::unix::fs::OpenOptionsExt;
        self.mode(mode)
    }
}

#[cfg(windows)]
impl OpenOptionsModeExt for OpenOptions {
    fn mode_opt(&mut self, _mode: u32) -> &mut Self {
        self
    }
}

/// (created, modified, accessed) as (secs, nsecs) since the Unix epoch.
/// unix: the real stat times. windows: created/modified/accessed SystemTime
/// (created may be unavailable on some filesystems -> 0,0).
pub fn meta_times(m: &Metadata) -> ((i64, i64), (i64, i64), (i64, i64)) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let created = (m.ctime(), m.ctime_nsec());
        let modified = (m.mtime(), m.mtime_nsec());
        let accessed = (m.atime(), m.atime_nsec());
        (created, modified, accessed)
    }
    #[cfg(windows)]
    {
        let created = st_time(m.created().ok());
        let modified = st_time(m.modified().ok());
        let accessed = st_time(m.accessed().ok());
        (created, modified, accessed)
    }
}

#[cfg(windows)]
fn st_time(t: Option<std::time::SystemTime>) -> (i64, i64) {
    match t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) {
        Some(d) => (d.as_secs() as i64, d.subsec_nanos() as i64),
        None => (0, 0),
    }
}

/// (dev, ino). unix: real values. windows: std has no stable inode -> (0,0).
pub fn meta_dev_ino(m: &Metadata) -> (u64, u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (m.dev(), m.ino())
    }
    #[cfg(windows)]
    {
        let _ = m;
        (0, 0)
    }
}

/// Permission bits as a u32 for bit tests. unix: real mode. windows:
/// approximated from the read-only flag.
pub fn perm_mode(m: &Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        PermExt::mode(&m.permissions())
    }
    #[cfg(windows)]
    {
        let _ = m;
        0o777
    }
}

pub fn has_mode_bit(m: &Metadata, bit: u32) -> bool {
    perm_mode(m) & bit != 0
}

/// Same as `read_exact_at_pos` for a shared reference (`pread` semantics).
/// unix: `FileExt::read_exact_at`. windows: seek/read/seek-back.
pub fn read_exact_at_ref(f: &File, buf: &mut [u8], off: u64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        f.read_exact_at(buf, off)
    }
    #[cfg(windows)]
    {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = f;
        let pos = f.stream_position()?;
        f.seek(SeekFrom::Start(off))?;
        let r = f.read_exact(buf);
        let _ = f.seek(SeekFrom::Start(pos));
        r
    }
}

/// Positional read that leaves the file position unchanged (POSIX `pread`).
/// unix: `FileExt::read_exact_at`. windows: seek/read/seek-back.
pub fn read_exact_at_pos(f: &mut File, buf: &mut [u8], off: u64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        f.read_exact_at(buf, off)
    }
    #[cfg(windows)]
    {
        use std::io::{Read, Seek, SeekFrom};
        let pos = f.stream_position()?;
        f.seek(SeekFrom::Start(off))?;
        let r = f.read_exact(buf);
        let _ = f.seek(SeekFrom::Start(pos));
        r
    }
}