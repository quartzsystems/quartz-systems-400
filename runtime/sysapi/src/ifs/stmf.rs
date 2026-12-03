// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! The runtime's whole stream files (`mi::io::stmf`) over the job's IFS
//! client: what `doc=file` and SQL file references read and write, with
//! the client's authority checks as the job's user.

use std::rc::Rc;

use ifs::Errno;
use ifs::client::IfsClient;
use ifs::ops::OpenArgs;
use ifs::ops::flags as f;
use mi::io::stmf::{StmfData, StmfError, StreamFiles, WriteMode};

/// The job's client as stream files.
pub(crate) struct ClientFiles(pub(crate) Rc<dyn IfsClient>);

/// A new file's permissions before the umask.
const MODE: u32 = 0o666;

fn err(e: Errno) -> StmfError {
    match e {
        Errno::ENOENT | Errno::ENOTDIR => StmfError::NotFound,
        Errno::EEXIST => StmfError::Exists,
        Errno::EACCES | Errno::EPERM => StmfError::Denied,
        Errno::EBUSY | Errno::EAGAIN => StmfError::InUse,
        Errno::EISDIR => StmfError::IsDir,
        Errno::ENOSPC => StmfError::NoSpace,
        Errno::EBADNAME | Errno::ENAMETOOLONG | Errno::EINVAL => StmfError::BadName,
        Errno::ENOTSUP => StmfError::Unavailable,
        other => StmfError::Other(other.code()),
    }
}

impl ClientFiles {
    fn read_all(&self, fd: i32) -> Result<StmfData, Errno> {
        let st = self.0.fstat(fd)?;
        if st.mode & 0o170_000 == 0o040_000 {
            return Err(Errno::EISDIR);
        }
        let mut bytes = Vec::new();
        loop {
            let got = self.0.read(fd, ifs::client::CHUNK)?;
            if got.is_empty() {
                break;
            }
            bytes.extend_from_slice(&got);
        }
        Ok(StmfData {
            bytes,
            ccsid: st.ccsid,
        })
    }

    fn write_all(&self, fd: i32, data: &[u8]) -> Result<(), Errno> {
        let mut done = 0;
        while done < data.len() {
            let end = data.len().min(done + ifs::client::CHUNK);
            let n = self.0.write(fd, &data[done..end])?;
            if n == 0 {
                return Err(Errno::EIO);
            }
            done += n;
        }
        Ok(())
    }
}

impl StreamFiles for ClientFiles {
    fn read(&self, path: &str) -> Result<StmfData, StmfError> {
        let fd = self.0.open(path, OpenArgs::new(f::O_RDONLY)).map_err(err)?;
        let r = self.read_all(fd);
        let _ = self.0.close(fd);
        r.map_err(err)
    }

    fn ccsid(&self, path: &str) -> Result<Option<u16>, StmfError> {
        match self.0.stat(path, true) {
            Ok(st) => Ok(Some(st.ccsid)),
            Err(Errno::ENOENT) => Ok(None),
            Err(e) => Err(err(e)),
        }
    }

    fn write(&self, path: &str, data: &[u8], mode: WriteMode, ccsid: u16) -> Result<(), StmfError> {
        let how = match mode {
            WriteMode::Create => f::O_EXCL,
            WriteMode::Replace => f::O_TRUNC,
            WriteMode::Append => f::O_APPEND,
        };
        let mut args = OpenArgs::new(f::O_WRONLY | f::O_CREAT | f::O_CCSID | how).mode(MODE);
        args.conversion_id = u32::from(ccsid);
        let fd = self.0.open(path, args).map_err(err)?;
        let r = self.write_all(fd, data);
        let c = self.0.close(fd);
        r.and(c).map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ifs::memory::MemIfs;

    #[test]
    fn reads_and_writes_through_the_client() {
        let sys = MemIfs::new();
        let f = ClientFiles(Rc::new(sys.client("QSTEST", 1, 37)));
        let p = "/home/QSTEST/a.txt";
        assert_eq!(f.ccsid(p), Ok(None));
        assert_eq!(f.read(p), Err(StmfError::NotFound));
        f.write(p, b"abc", WriteMode::Create, 1208).unwrap();
        assert_eq!(f.ccsid(p), Ok(Some(1208)));
        assert_eq!(
            f.write(p, b"x", WriteMode::Create, 37),
            Err(StmfError::Exists)
        );
        f.write(p, b"de", WriteMode::Append, 37).unwrap();
        let d = f.read(p).unwrap();
        assert_eq!((d.bytes.as_slice(), d.ccsid), (&b"abcde"[..], 1208));
        f.write(p, b"z", WriteMode::Replace, 37).unwrap();
        assert_eq!(f.read(p).unwrap().bytes, b"z");
        assert_eq!(f.read("/home/QSTEST"), Err(StmfError::IsDir));
        assert_eq!(
            f.write("/nodir/a", b"z", WriteMode::Replace, 37),
            Err(StmfError::NotFound)
        );
        // Another user cannot write in QSTEST's home.
        let other = ClientFiles(Rc::new(sys.client("QUSER", 2, 37)));
        assert_eq!(
            other.write("/home/QSTEST/b", b"z", WriteMode::Replace, 37),
            Err(StmfError::Denied)
        );
    }
}
