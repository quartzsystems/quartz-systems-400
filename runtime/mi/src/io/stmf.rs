// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! Whole stream files for the runtime: the documents `XML-INTO`,
//! `XML-SAX` and `DATA-INTO` read with `doc=file`, the ones `DATA-GEN`
//! writes, and SQL's file reference variables. The job gives the
//! implementation (`sysapi::ifs::configure` installs one over the job's
//! IFS client, so the IFS checks authority as the job's user); a job
//! without one reaches no file ([`StmfError::Unavailable`]).
//! [`MemFiles`] holds files in memory for tests.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Why a stream file could not be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StmfError {
    /// No object has the name (or a directory on the way is missing).
    #[error("not found")]
    NotFound,
    /// The file exists and was to be created.
    #[error("already exists")]
    Exists,
    /// The job's user lacks the authority.
    #[error("not authorized")]
    Denied,
    /// Another job holds the file in a way that excludes this use.
    #[error("in use")]
    InUse,
    /// The name is a directory.
    #[error("a directory")]
    IsDir,
    /// No room for the data.
    #[error("no space")]
    NoSpace,
    /// The name is not valid.
    #[error("name not valid")]
    BadName,
    /// The job has no file system.
    #[error("no file system")]
    Unavailable,
    /// Another error: the IBM `errno` value.
    #[error("errno {0}")]
    Other(i32),
}

/// How a write meets a file that exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteMode {
    /// The file must not exist.
    Create,
    /// An existing file's data is replaced; a missing one is created.
    Replace,
    /// The data goes after an existing file's; a missing one is created.
    Append,
}

/// A file's bytes and the CCSID it is tagged with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StmfData {
    /// The bytes as stored.
    pub bytes: Vec<u8>,
    /// The file's CCSID tag.
    pub ccsid: u16,
}

/// Stream files as the job's user reaches them.
pub trait StreamFiles {
    /// A file's whole data.
    ///
    /// # Errors
    ///
    /// The file cannot be read.
    fn read(&self, path: &str) -> Result<StmfData, StmfError>;

    /// A file's CCSID tag; `None` when nothing has the name.
    ///
    /// # Errors
    ///
    /// The name cannot be looked up.
    fn ccsid(&self, path: &str) -> Result<Option<u16>, StmfError>;

    /// Write bytes: a file the write creates is tagged `ccsid`; an
    /// existing file keeps its tag (the caller encodes for it).
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    fn write(&self, path: &str, data: &[u8], mode: WriteMode, ccsid: u16) -> Result<(), StmfError>;
}

/// Files in memory, shared by clones: a name is a path, a directory any
/// prefix ending at a slash of a name in `dirs`.
#[derive(Clone, Debug, Default)]
pub struct MemFiles {
    files: Rc<RefCell<HashMap<String, StmfData>>>,
    dirs: Rc<RefCell<Vec<String>>>,
}

impl MemFiles {
    /// Files under the directories named (`/tmp`, `/home/X`).
    #[must_use]
    pub fn with_dirs(dirs: &[&str]) -> Self {
        let m = Self::default();
        m.dirs
            .borrow_mut()
            .extend(dirs.iter().map(|d| d.trim_end_matches('/').to_string()));
        m
    }

    /// Put a file.
    pub fn put(&self, path: &str, bytes: &[u8], ccsid: u16) {
        self.files.borrow_mut().insert(
            path.to_string(),
            StmfData {
                bytes: bytes.to_vec(),
                ccsid,
            },
        );
    }

    /// A file's data.
    #[must_use]
    pub fn get(&self, path: &str) -> Option<StmfData> {
        self.files.borrow().get(path).cloned()
    }

    fn dir_exists(&self, path: &str) -> bool {
        let parent = path.rsplit_once('/').map_or("", |(d, _)| d);
        parent.is_empty() || self.dirs.borrow().iter().any(|d| d == parent)
    }
}

impl StreamFiles for MemFiles {
    fn read(&self, path: &str) -> Result<StmfData, StmfError> {
        if self.dirs.borrow().iter().any(|d| d == path) {
            return Err(StmfError::IsDir);
        }
        self.get(path).ok_or(StmfError::NotFound)
    }

    fn ccsid(&self, path: &str) -> Result<Option<u16>, StmfError> {
        Ok(self.get(path).map(|d| d.ccsid))
    }

    fn write(&self, path: &str, data: &[u8], mode: WriteMode, ccsid: u16) -> Result<(), StmfError> {
        if !self.dir_exists(path) {
            return Err(StmfError::NotFound);
        }
        if self.dirs.borrow().iter().any(|d| d == path) {
            return Err(StmfError::IsDir);
        }
        let mut files = self.files.borrow_mut();
        match (files.get_mut(path), mode) {
            (Some(_), WriteMode::Create) => Err(StmfError::Exists),
            (Some(f), WriteMode::Replace) => {
                f.bytes = data.to_vec();
                Ok(())
            }
            (Some(f), WriteMode::Append) => {
                f.bytes.extend_from_slice(data);
                Ok(())
            }
            (None, _) => {
                files.insert(
                    path.to_string(),
                    StmfData {
                        bytes: data.to_vec(),
                        ccsid,
                    },
                );
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_as_the_mode_says() {
        let m = MemFiles::with_dirs(&["/tmp"]);
        let f: &dyn StreamFiles = &m;
        assert_eq!(f.read("/tmp/a"), Err(StmfError::NotFound));
        f.write("/tmp/a", b"ab", WriteMode::Create, 1208).unwrap();
        assert_eq!(
            f.write("/tmp/a", b"x", WriteMode::Create, 37),
            Err(StmfError::Exists)
        );
        f.write("/tmp/a", b"cd", WriteMode::Append, 37).unwrap();
        assert_eq!(f.read("/tmp/a").unwrap().bytes, b"abcd");
        f.write("/tmp/a", b"e", WriteMode::Replace, 37).unwrap();
        let d = f.read("/tmp/a").unwrap();
        assert_eq!((d.bytes.as_slice(), d.ccsid), (&b"e"[..], 1208));
        assert_eq!(
            f.write("/nodir/a", b"e", WriteMode::Replace, 37),
            Err(StmfError::NotFound)
        );
        assert_eq!(f.read("/tmp"), Err(StmfError::IsDir));
        assert_eq!(f.ccsid("/tmp/b"), Ok(None));
    }
}
