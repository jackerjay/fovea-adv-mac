//! Shared by the two signed executables. Never accept an executable path or PID from a window.
use fovea_adv_core::lifecycle::{identifier, valid};
use std::{
    env, io,
    os::unix::{
        ffi::OsStrExt,
        fs::{FileTypeExt, MetadataExt},
        io::AsRawFd,
        net::UnixStream,
    },
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bundle {
    pub app: PathBuf,
    pub service: PathBuf,
    pub context: String,
}
impl Bundle {
    pub fn current(expected: &str) -> io::Result<Self> {
        let exe = env::current_exe()?.canonicalize()?;
        let reject = || io::Error::from(io::ErrorKind::PermissionDenied);
        let dir = exe.parent().ok_or_else(reject)?;
        let contents = dir.parent().ok_or_else(reject)?;
        let root = contents.parent().ok_or_else(reject)?;
        if !exe.ends_with(expected)
            || !dir.ends_with("MacOS")
            || !contents.ends_with("Contents")
            || !root.extension().is_some_and(|v| v == "app")
        {
            return Err(reject());
        }
        let app = dir.join("FoveaADV");
        let service = dir.join("FoveaService");
        let mut key = dir.as_os_str().as_bytes().to_vec();
        for path in [&app, &service] {
            let meta = path.symlink_metadata()?;
            if !meta.is_file() || meta.mode() & 0o111 == 0 || meta.mode() & 0o002 != 0 {
                return Err(reject());
            }
            key.extend_from_slice(&meta.dev().to_be_bytes());
            key.extend_from_slice(&meta.ino().to_be_bytes());
        }
        Ok(Self {
            app,
            service,
            context: identifier(&key),
        })
    }
}

// LOCAL_PEERPID is an additional check on connections already restricted by owner and mode.
pub fn pid_matches(pid: libc::pid_t, want: &Path) -> bool {
    if pid <= 1 {
        return false;
    }
    let mut bytes = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the byte buffer is writable for exactly the passed length.
    let n = unsafe { libc::proc_pidpath(pid, bytes.as_mut_ptr().cast(), bytes.len() as u32) };
    n > 0 && bytes.split(|b| *b == 0).next() == Some(want.as_os_str().as_bytes())
}
pub fn peer_matches(stream: &UnixStream, want: &Path) -> bool {
    peer_pid(stream).is_some_and(|pid| pid_matches(pid, want))
}
pub fn peer_pid(stream: &UnixStream) -> Option<libc::pid_t> {
    let mut pid: libc::pid_t = 0;
    let mut length = std::mem::size_of_val(&pid) as libc::socklen_t;
    // SAFETY: pid and length live throughout getsockopt and have Darwin's expected layout.
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            std::ptr::addr_of_mut!(pid).cast(),
            &mut length,
        )
    };
    (rc == 0 && length as usize == std::mem::size_of_val(&pid) && pid > 1).then_some(pid)
}

// Only offline verification uses this directory. It never aliases the real user cache.
pub fn verification_home(nonce: &str) -> io::Result<PathBuf> {
    if !valid(nonce) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(PathBuf::from("/tmp").join(format!("adv-{nonce}")))
}

pub(crate) fn private_socket(dir: &Path, name: &str) -> io::Result<UnixStream> {
    let path = dir.join(name);
    let root = dir.symlink_metadata()?;
    let socket = path.symlink_metadata()?;
    // SAFETY: geteuid takes no arguments. getpeereid borrows the connected
    // descriptor and writes to two live, correctly typed stack locations.
    let uid = unsafe { libc::geteuid() };
    if !root.is_dir()
        || root.uid() != uid
        || root.mode() & 0o777 != 0o700
        || !socket.file_type().is_socket()
        || socket.uid() != uid
        || socket.mode() & 0o777 != 0o600
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let stream = UnixStream::connect(path)?;
    let (mut peer, mut group) = (0, 0);
    if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut peer, &mut group) } != 0 || peer != uid {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(stream)
}
