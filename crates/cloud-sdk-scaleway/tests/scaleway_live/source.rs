//! Unix-only, owner-checked, descriptor-relative input. Never resolve a configurable filename.

use super::Check;
use cloud_sdk_sanitization::{SecretBoxBytes, SecretBuffer};
use cloud_sdk_scaleway::credentials::XAuthToken;
use cloud_sdk_scaleway::identity::ResourceId;
use rustix::fs::{AtFlags, FileType, Mode, OFlags, Stat, fstat, open, openat, statat};
use rustix::process::{getegid, geteuid, getgid, getuid};
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path};

const INVALID: &str = "credential source unavailable or rejected";
const NAME: &str = ".scaleway";
const MAX_BYTES: usize = 60; // 20 + CRLF + 36 + optional CRLF
const BUFFER: usize = MAX_BYTES + 1;

fn operator(uid: u32, euid: u32, gid: u32, egid: u32) -> Check<u32> {
    if uid == 0 || uid != euid || gid != egid {
        return Err(INVALID);
    }
    Ok(uid)
}

// A multi-service run reads the file once. Each service-bound client takes
// one protected copy; neither key bytes nor credentials are returned to CLI code.
pub(super) struct Key(SecretBoxBytes);

impl Key {
    pub(super) fn into_token(self) -> Check<XAuthToken> {
        XAuthToken::from_protected(self.0).map_err(|_| INVALID)
    }

    pub(super) fn for_client(&self) -> Check<XAuthToken> {
        let protected = self
            .0
            .with_secret(|value| SecretBoxBytes::try_from_slice(value, 36));
        XAuthToken::from_protected(protected.map_err(|_| INVALID)?).map_err(|_| INVALID)
    }
}

pub(super) fn load(home: &Path) -> Check<Key> {
    let owner = operator(
        getuid().as_raw(),
        geteuid().as_raw(),
        getgid().as_raw(),
        getegid().as_raw(),
    )?;
    let mut parts = home.components();
    if parts.next() != Some(Component::RootDir) {
        return Err(INVALID);
    }
    let root = open("/", flags() | OFlags::DIRECTORY, Mode::empty()).map_err(|_| INVALID)?;
    let dir = descend(File::from(root), parts.as_path(), owner)?;
    read_file(&dir, owner)
}

fn flags() -> OFlags {
    OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::NOCTTY
}

fn descend(mut dir: File, path: &Path, owner: u32) -> Check<File> {
    if path.as_os_str().is_empty() {
        return Err(INVALID);
    }
    for part in path.components() {
        let Component::Normal(name) = part else {
            return Err(INVALID);
        };
        let parent = dir.metadata().map_err(|_| INVALID)?;
        if !parent.is_dir()
            || (parent.uid() != 0 && parent.uid() != owner)
            || parent.mode() & 0o022 != 0
        {
            return Err(INVALID);
        }
        let next =
            openat(&dir, name, flags() | OFlags::DIRECTORY, Mode::empty()).map_err(|_| INVALID)?;
        dir = File::from(next);
    }
    private_home(&dir, owner)?;
    Ok(dir)
}

fn private_home(dir: &File, owner: u32) -> Check {
    let meta = dir.metadata().map_err(|_| INVALID)?;
    // Group traversal alone neither lists entries nor permits replacement.
    // The credential itself must still be a private, single-link file.
    if !meta.is_dir() || meta.uid() != owner || !matches!(meta.mode() & 0o7777, 0o700 | 0o710) {
        return Err(INVALID);
    }
    Ok(())
}

fn checked(stat: Stat, owner: u32) -> Check<Stat> {
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
        || stat.st_uid != owner
        || stat.st_nlink != 1
        || !matches!(stat.st_mode & 0o7777, 0o400 | 0o600)
        || !(57..=60).contains(&stat.st_size)
    {
        return Err(INVALID);
    }
    Ok(stat)
}

fn at_name(dir: &File, owner: u32) -> Check<Stat> {
    let stat = statat(dir, NAME, AtFlags::SYMLINK_NOFOLLOW).map_err(|_| INVALID)?;
    checked(stat, owner)
}

fn same(a: &Stat, b: &Stat) -> Check {
    if a.st_dev != b.st_dev
        || a.st_ino != b.st_ino
        || a.st_size != b.st_size
        || a.st_mode != b.st_mode
    {
        return Err(INVALID);
    }
    Ok(())
}

fn read_file(dir: &File, owner: u32) -> Check<Key> {
    private_home(dir, owner)?;
    let before = at_name(dir, owner)?;
    let fd = openat(dir, NAME, flags(), Mode::empty()).map_err(|_| INVALID)?;
    let mut file = File::from(fd);
    same(
        &before,
        &checked(fstat(&file).map_err(|_| INVALID)?, owner)?,
    )?;
    let initial = file.metadata().map_err(|_| INVALID)?;
    let len = usize::try_from(before.st_size).map_err(|_| INVALID)?;
    let token = read_bounded(&mut file, len, &mut [0; BUFFER])?;
    let after = file.metadata().map_err(|_| INVALID)?;
    if initial.ctime() != after.ctime()
        || initial.ctime_nsec() != after.ctime_nsec()
        || initial.mtime() != after.mtime()
        || initial.mtime_nsec() != after.mtime_nsec()
    {
        return Err(INVALID);
    }
    same(
        &before,
        &checked(fstat(&file).map_err(|_| INVALID)?, owner)?,
    )?;
    same(&before, &at_name(dir, owner)?)?;
    private_home(dir, owner)?;
    Ok(token)
}

fn read_bounded(reader: &mut impl Read, expected: usize, bytes: &mut [u8; BUFFER]) -> Check<Key> {
    let mut scratch = SecretBuffer::new(bytes);
    let mut n = 0;
    loop {
        let tail = scratch.as_mut_slice().get_mut(n..).ok_or(INVALID)?;
        let count = reader.read(tail).map_err(|_| INVALID)?;
        if count == 0 {
            break;
        }
        n = n
            .checked_add(count)
            .filter(|n| *n <= MAX_BYTES)
            .ok_or(INVALID)?;
    }
    if n != expected {
        return Err(INVALID);
    }
    parse(scratch.as_mut_slice().get_mut(..n).ok_or(INVALID)?)
}

fn parse(bytes: &mut [u8]) -> Check<Key> {
    let (access, rest) = bytes.split_at_mut_checked(20).ok_or(INVALID)?;
    if !access.starts_with(b"SCW")
        || !access
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return Err(INVALID);
    }
    let (tail, ending): (&mut [u8], &[u8]) = match rest {
        [b'\n', tail @ ..] => (tail, b"\n"),
        [b'\r', b'\n', tail @ ..] => (tail, b"\r\n"),
        _ => return Err(INVALID),
    };
    let (secret, suffix) = tail.split_at_mut_checked(36).ok_or(INVALID)?;
    if !suffix.is_empty() && suffix != ending {
        return Err(INVALID);
    }
    // Reuse the canonical, non-nil UUID grammar without allocating a string.
    ResourceId::new(std::str::from_utf8(secret).map_err(|_| INVALID)?).map_err(|_| INVALID)?;
    SecretBoxBytes::try_from_slice(secret, 36)
        .map(Key)
        .map_err(|_| INVALID)
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
