// Copyright (C), 2026 Quartz Systems. Some rights reserved. This work is
// licensed under the terms of the MIT license which can be found in the
// root directory of this project.

//! A file share over the IFS: [`IfsShare`], the library's `ShareBackend`,
//! with every call made through the job's [`ifs::client::IfsClient`] on
//! the [`IfsWorker`] thread, so the IFS checks and audits each one as the
//! job's profile.
//!
//! - Names: looked up and stored by the IFS's own rules (case-insensitive
//!   and case-preserving on `/` and `/QSYS.LIB`, case-sensitive under
//!   `/QOpenSys`); the share reports the case sensitivity of its root.
//! - Share modes: an open with data access opens its descriptor with the
//!   matching `O_SHARE_*`, so opens in other jobs are refused as the IFS
//!   refuses them; attribute-only opens take no descriptor.
//! - DOS attributes: read-only, hidden, system and archive are the IFS's
//!   `*READONLY`, `*HIDDEN`, `*SYSTEM` and `*PCARCHIVE`.
//! - Short names: made from file numbers ([`short`]); a path may name a
//!   file by its short name.
//! - File IDs: the IFS file ID (number and generation); a handle finds its
//!   object by it after a rename.
//! - Leases: the job's are in the IFS's lease table ([`lease`]), so an
//!   open, write, rename or removal by another job breaks them.
//! - Change notify: every job's changes to a watched directory (and below
//!   it) come from the IFS ([`watch`]).

mod handle;
pub mod info;
pub mod lease;
pub mod pattern;
mod short;
pub mod text;
pub mod watch;
pub mod worker;

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use ifs::Errno;
use ifs::client::IfsClient;
use ifs::ops::audit::FileId;
use ifs::ops::flags::{
    O_CCSID, O_CREAT, O_EXCL, O_INHERITMODE, O_RDONLY, O_RDWR, O_SHARE_NONE, O_SHARE_RDONLY,
    O_SHARE_RDWR, O_SHARE_WRONLY, O_TRUNC, O_WRONLY, S_IFDIR, S_IFMT,
};
use ifs::ops::{Attr, OpenArgs, RenameMode, Stat};
use smb_server::{
    BackendCapabilities, FileInfo, Handle, OpenAction, OpenIntent, OpenOptions, ShareBackend,
    SmbError, SmbPath, SmbResult, VolumeInfo,
};

use handle::Fd;
pub use handle::IfsHandle;
use handle::leaf;
use info::{OPENED, file_info, smb_error};
pub use lease::{LeaseLink, Observer};
pub use text::TextConversion;
use text::Xlate;
pub use worker::{IfsWorker, MakeClient};

/// `FILE_SHARE_READ`.
const SHARE_READ: u32 = 0x1;
/// `FILE_SHARE_WRITE`.
const SHARE_WRITE: u32 = 0x2;

/// A file share rooted at an IFS directory.
pub struct IfsShare {
    io: Arc<IfsWorker>,
    root: String,
    read_only: bool,
    case_sensitive: bool,
    leases: Option<Arc<LeaseLink>>,
    conversion: Option<Arc<TextConversion>>,
}

impl IfsShare {
    /// A share of the directory `root` (an absolute IFS path); `read_only`
    /// is the share's permission, which narrows the IFS's and never widens
    /// it.
    ///
    /// # Errors
    ///
    /// When `root` is not a directory the job can reach.
    pub async fn new(io: Arc<IfsWorker>, root: &str, read_only: bool) -> SmbResult<Self> {
        let root = normalize(root);
        let r = root.clone();
        let case_sensitive = io
            .call(move |c| {
                let st = c.stat(&r, true)?;
                if st.mode & S_IFMT != S_IFDIR {
                    return Err(Errno::ENOTDIR);
                }
                Ok(c.statvfs(&r).is_ok_and(|v| v.case_sensitive))
            })
            .await
            .map_err(smb_error)?;
        Ok(Self {
            io,
            root,
            read_only,
            case_sensitive,
            leases: None,
            conversion: None,
        })
    }

    /// Its leases go to the IFS's lease table through `link`.
    #[must_use]
    pub fn with_leases(mut self, link: Arc<LeaseLink>) -> Self {
        self.leases = Some(link);
        self
    }

    /// Its text files are converted as `t` says ([`text`]).
    #[must_use]
    pub fn with_conversion(mut self, t: TextConversion) -> Self {
        self.conversion = Some(Arc::new(t));
        self
    }

    /// The IFS path of a share path.
    #[must_use]
    pub fn ifs_path(&self, p: &SmbPath) -> String {
        join(&self.root, p.components())
    }
}

fn normalize(root: &str) -> String {
    let t = root.trim_end_matches('/');
    if t.is_empty() {
        "/".to_owned()
    } else {
        t.to_owned()
    }
}

fn join(root: &str, parts: &[String]) -> String {
    let mut out = root.to_owned();
    for p in parts {
        if !out.ends_with('/') {
            out.push('/');
        }
        out.push_str(p);
    }
    out
}

fn parent(path: &str) -> &str {
    match path.rfind('/') {
        Some(i) if i > 0 => &path[..i],
        _ => "/",
    }
}

/// Removes the file or empty directory `path` names.
fn remove(c: &dyn IfsClient, path: &str) -> ifs::Result<()> {
    let st = c.stat(path, false)?;
    if st.mode & S_IFMT == S_IFDIR {
        c.rmdir(path)
    } else {
        c.unlink(path)
    }
}

/// The `O_SHARE_*` of a CREATE's `ShareAccess`.
fn share_flag(share: Option<u32>) -> u32 {
    match share.map(|s| (s & SHARE_READ != 0, s & SHARE_WRITE != 0)) {
        None | Some((true, true)) => O_SHARE_RDWR,
        Some((true, false)) => O_SHARE_RDONLY,
        Some((false, true)) => O_SHARE_WRONLY,
        Some((false, false)) => O_SHARE_NONE,
    }
}

/// What a synchronous open found.
struct Opened {
    is_dir: bool,
    fd: Option<Fd>,
    action: OpenAction,
    id: Option<FileId>,
    xlate: Option<Xlate>,
    /// What it read of the object, for the CREATE's own stat.
    info: Option<FileInfo>,
}

/// The file ID among `attrs`.
fn id_in(attrs: &[Attr]) -> Option<FileId> {
    attrs.iter().find_map(|a| match a {
        Attr::FileId(id) => Some(*id),
        _ => None,
    })
}

/// The CCSID among `attrs`.
fn ccsid_in(attrs: &[Attr]) -> Option<u16> {
    attrs.iter().find_map(|a| match a {
        Attr::Ccsid(v) => Some(*v),
        _ => None,
    })
}

/// A missing object: [`SmbError::PathNotFound`] when its directory is
/// missing too.
fn missing(c: &dyn IfsClient, path: &str) -> SmbError {
    match c.stat(parent(path), true) {
        Ok(st) if st.mode & S_IFMT == S_IFDIR => SmbError::NotFound,
        _ => SmbError::PathNotFound,
    }
}

/// The share's conversion of the file at `path` in `ccsid`, when it
/// converts.
fn xlate_of(path: &str, ccsid: Option<u16>, t: Option<&TextConversion>) -> Option<Xlate> {
    let t = t.filter(|t| t.applies(path.rsplit('/').next().unwrap_or("")))?;
    Xlate::between(ccsid?, t.ccsid)
}

/// What an open found at `path` from its stat and attributes.
fn found(
    path: &str,
    root: &str,
    st: &Stat,
    attrs: &[Attr],
    conv: Option<&TextConversion>,
) -> (Option<FileId>, Option<Xlate>, FileInfo) {
    let dir = st.mode & S_IFMT == S_IFDIR;
    let xlate = if dir {
        None
    } else {
        xlate_of(path, ccsid_in(attrs), conv)
    };
    (id_in(attrs), xlate, file_info(leaf(path, root), st, attrs))
}

/// Make the file or directory `path` does not name yet: the make, then
/// one request for what the open reports.
fn create_sync(
    c: &dyn IfsClient,
    path: &str,
    root: &str,
    opts: &OpenOptions,
    conv: Option<&TextConversion>,
    oflag: u32,
) -> SmbResult<Opened> {
    if matches!(opts.intent, OpenIntent::Open | OpenIntent::Truncate) {
        return Err(missing(c, path));
    }
    let made = |e: Errno| {
        if e == Errno::ENOENT {
            missing(c, path)
        } else {
            smb_error(e)
        }
    };
    let fd = if opts.directory {
        c.mkdir(path, 0o777).map_err(made)?;
        None
    } else {
        let oflag = oflag | O_CREAT | O_EXCL | O_INHERITMODE;
        // A file made through a converting share is in the share's CCSID.
        let args = match conv.filter(|t| t.applies(path.rsplit('/').next().unwrap_or(""))) {
            Some(t) => OpenArgs::new(oflag | O_CCSID)
                .mode(0o666)
                .conv(u32::from(t.ccsid)),
            None => OpenArgs::new(oflag).mode(0o666),
        };
        Some(Fd {
            fd: c.open(path, args).map_err(made)?,
            write: opts.write,
        })
    };
    let (id, xlate, info) = match c.stat_attrs(path, OPENED, true) {
        Ok((st, attrs)) => {
            let (id, x, info) = found(path, root, &st, &attrs, conv);
            (id, x, Some(info))
        }
        Err(_) => (None, None, None),
    };
    Ok(Opened {
        is_dir: opts.directory,
        fd,
        action: OpenAction::Created,
        id,
        xlate,
        info,
    })
}

/// Open `path`: one request to find it with what the open reports, one
/// more for a descriptor when the open has data access.
fn open_sync(
    c: &dyn IfsClient,
    path: &str,
    root: &str,
    opts: OpenOptions,
    conv: Option<&TextConversion>,
) -> SmbResult<Opened> {
    let existing = match c.stat_attrs(path, OPENED, true) {
        Ok(found) => Some(found),
        Err(Errno::ENOENT) => None,
        Err(e) => return Err(smb_error(e)),
    };
    let access = match (opts.read, opts.write) {
        (_, false) => O_RDONLY,
        (false, true) => O_WRONLY,
        (true, true) => O_RDWR,
    };
    let share = share_flag(opts.share_access);
    let Some((st, attrs)) = existing else {
        return create_sync(c, path, root, &opts, conv, access | share);
    };
    if opts.intent == OpenIntent::Create {
        return Err(SmbError::Exists);
    }
    let is_dir = st.mode & S_IFMT == S_IFDIR;
    let (id, xlate, info) = found(path, root, &st, &attrs, conv);
    if is_dir {
        if opts.non_directory {
            return Err(SmbError::IsDirectory);
        }
        return Ok(Opened {
            is_dir,
            fd: None,
            action: OpenAction::Opened,
            id,
            xlate: None,
            info: Some(info),
        });
    }
    if opts.directory {
        return Err(SmbError::NotADirectory);
    }
    let truncate = matches!(
        opts.intent,
        OpenIntent::Truncate | OpenIntent::OverwriteOrCreate
    );
    let action = if truncate {
        OpenAction::Overwritten
    } else {
        OpenAction::Opened
    };
    // An open without data access (attributes, the server's own) takes its
    // descriptor when it first reads.
    if !opts.write && !truncate && opts.share_access.is_none() {
        return Ok(Opened {
            is_dir,
            fd: None,
            action,
            id,
            xlate,
            info: Some(info),
        });
    }
    let oflag = access | share | if truncate { O_TRUNC } else { 0 };
    let fd = c.open(path, OpenArgs::new(oflag)).map_err(smb_error)?;
    Ok(Opened {
        is_dir,
        fd: Some(Fd {
            fd,
            write: opts.write,
        }),
        action,
        id,
        xlate,
        // A truncated file is not what was read before.
        info: (!truncate).then_some(info),
    })
}

#[async_trait]
impl ShareBackend for IfsShare {
    async fn open(
        &self,
        path: &SmbPath,
        opts: OpenOptions,
    ) -> SmbResult<(Box<dyn Handle>, OpenAction)> {
        let p = self.ifs_path(path);
        let conv = self.conversion.clone();
        let root = self.root.clone();
        let (full, opened) = self
            .io
            .call(move |c| {
                let p = short::long_path(c, &root, &p);
                let opened = open_sync(c, &p, &root, opts, conv.as_deref());
                Ok((p, opened))
            })
            .await
            .map_err(smb_error)?;
        let opened = opened?;
        let handle = IfsHandle {
            io: self.io.clone(),
            path: Mutex::new(full),
            id: opened.id,
            is_dir: opened.is_dir,
            fd: Mutex::new(opened.fd),
            root: self.root.clone(),
            leases: self.leases.clone(),
            reserved: Mutex::default(),
            xlate: opened.xlate.map(Arc::new),
            primed: Mutex::new(opened.info),
        };
        Ok((Box::new(handle), opened.action))
    }

    async fn unlink(&self, path: &SmbPath) -> SmbResult<()> {
        let p = self.ifs_path(path);
        let root = self.root.clone();
        self.io
            .call(move |c| {
                let p = short::long_path(c, &root, &p);
                remove(c, &p)
            })
            .await
            .map_err(smb_error)
    }

    /// Delete on close: the name is removed only while it still names the
    /// file the open was on (its IFS file ID); a file another job or
    /// client put under the name since stays.
    async fn unlink_open(&self, path: &SmbPath, file_index: u64) -> SmbResult<()> {
        if file_index == 0 {
            return self.unlink(path).await;
        }
        let p = self.ifs_path(path);
        let root = self.root.clone();
        self.io
            .call(move |c| {
                let p = short::long_path(c, &root, &p);
                if info::index_at(c, &p)? != file_index {
                    return Err(Errno::ENOENT);
                }
                remove(c, &p)
            })
            .await
            .map_err(smb_error)
    }

    async fn rename(&self, from: &SmbPath, to: &SmbPath, replace_if_exists: bool) -> SmbResult<()> {
        let (f, t) = (self.ifs_path(from), self.ifs_path(to));
        let root = self.root.clone();
        self.io
            .call(move |c| {
                let f = short::long_path(c, &root, &f);
                // A file renamed to its own short name takes it as its name.
                let t = match short::long_path(c, &root, &t) {
                    l if l == f => t,
                    l => l,
                };
                let src = c.stat(&f, false)?;
                let mode = match c.stat(&t, false) {
                    // The same object under another spelling.
                    Ok(dst) if dst.ino == src.ino && dst.dev == src.dev => RenameMode::Keep,
                    Ok(dst) if dst.mode & S_IFMT == S_IFDIR => {
                        return Ok(Err(SmbError::AccessDenied));
                    }
                    Ok(_) if !replace_if_exists => return Ok(Err(SmbError::Exists)),
                    Ok(_) => RenameMode::Unlink,
                    Err(_) => RenameMode::Keep,
                };
                Ok(c.rename(&f, &t, mode).map_err(smb_error))
            })
            .await
            .map_err(smb_error)?
    }

    fn capabilities(&self) -> BackendCapabilities {
        let mut caps = BackendCapabilities::default();
        caps.is_read_only = self.read_only;
        caps.case_sensitive = self.case_sensitive;
        caps
    }

    async fn volume_info(&self) -> SmbResult<VolumeInfo> {
        let root = self.root.clone();
        let v = self
            .io
            .call(move |c| c.statvfs(&root))
            .await
            .map_err(smb_error)?;
        let mut info = VolumeInfo::default();
        let unit = if v.frsize == 0 {
            v.bsize.max(512)
        } else {
            v.frsize
        };
        info.bytes_per_sector = u32::try_from(unit).unwrap_or(4096);
        info.sectors_per_allocation_unit = 1;
        info.total_allocation_units = v.blocks;
        info.actual_available_allocation_units = v.bfree;
        info.caller_available_allocation_units = v.bavail;
        info.serial_number = v.fsid;
        if v.namemax > 0 {
            info.max_name_length = u32::try_from(v.namemax).unwrap_or(255);
        }
        Ok(info)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_share_modes() {
        assert_eq!(join("/", &["a".into(), "b".into()]), "/a/b");
        assert_eq!(join("/home/x", &[]), "/home/x");
        assert_eq!(normalize("/home/x/"), "/home/x");
        assert_eq!(parent("/a"), "/");
        assert_eq!(share_flag(None), O_SHARE_RDWR);
        assert_eq!(share_flag(Some(0)), O_SHARE_NONE);
        assert_eq!(share_flag(Some(1)), O_SHARE_RDONLY);
        assert_eq!(share_flag(Some(7)), O_SHARE_RDWR);
    }
}
