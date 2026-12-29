use core::fmt;

use sha2::{Digest as _, Sha256};

use super::{Blob, Digest, Error, Repository, target::Target};

/// Per-request payload limit of the neutral buffered HTTP adapter.
pub const MAX_UPLOAD_CHUNK_BYTES: usize = cloud_sdk::operation::LARGE_BODY_BYTES;

/// A linear, repository-bound upload session. Only an acknowledged successful
/// POST or PATCH creates one. Dropping this value never dispatches cleanup.
///
/// There is no clone, arbitrary resume URL, offset setter or implicit retry.
/// A lost response requires reconciliation outside the supported operation set.
#[must_use]
pub struct Upload<'a> {
    repository: Repository<'a>,
    target: Target,
    progress: Progress,
}

pub(super) struct Progress {
    expected: Blob,
    pub hash: Sha256,
    offset: u64,
    minimum: u64,
}

pub(super) struct Chunk {
    pub target: Target,
    pub range: Option<Target>,
    pub progress: Progress,
}

impl<'a> Upload<'a> {
    pub(super) fn start(
        repository: Repository<'a>,
        expected: Blob,
        location: &str,
        minimum: Option<u64>,
    ) -> Result<Self, Error> {
        if minimum == Some(0) {
            return Err(Error::Range);
        }
        let max = u64::try_from(MAX_UPLOAD_CHUNK_BYTES).map_err(|_| Error::Limit)?;
        if expected.size > max && minimum.is_some_and(|size| size > max) {
            return Err(Error::Limit);
        }
        let target = Target::session(repository, location, None)?;
        Ok(Self {
            repository,
            target,
            progress: Progress {
                expected,
                hash: Sha256::new(),
                offset: 0,
                minimum: minimum.unwrap_or(1),
            },
        })
    }

    /// The project, region and repository selected before initiation.
    #[must_use]
    pub const fn repository(&self) -> Repository<'a> {
        self.repository
    }

    /// Identity of the complete content, not the last chunk.
    #[must_use]
    pub const fn expected(&self) -> Blob {
        self.progress.expected
    }

    /// First unsent byte after the last validated server acknowledgment.
    #[must_use]
    pub const fn offset(&self) -> u64 {
        self.progress.offset
    }

    /// Smallest non-final PATCH this session accepts.
    #[must_use]
    pub const fn minimum_chunk_bytes(&self) -> u64 {
        self.progress.minimum
    }

    pub(super) fn chunk(
        self,
        repo: Repository<'_>,
        bytes: &[u8],
        close: bool,
    ) -> Result<Chunk, Error> {
        if bytes.len() > MAX_UPLOAD_CHUNK_BYTES {
            return Err(Error::Limit);
        }
        let size = u64::try_from(bytes.len()).map_err(|_| Error::Limit)?;
        let mut chunk = self.advance(repo, size, close)?;
        let progress = &mut chunk.progress;
        progress.hash.update(bytes);
        if let Some(expected) = progress.final_digest() {
            Digest::finish(progress.hash.clone()).check(Some(expected))?;
        }
        Ok(chunk)
    }

    pub(super) fn advance(
        self,
        repo: Repository<'_>,
        size: u64,
        close: bool,
    ) -> Result<Chunk, Error> {
        if repo != self.repository {
            return Err(Error::Binding);
        }
        let mut progress = self.progress;
        let start = progress.offset;
        let next = start.checked_add(size).ok_or(Error::Limit)?;
        let expected = progress.expected;
        if next > expected.size || (close && next != expected.size) {
            return Err(Error::Size);
        }
        if !close && (size == 0 || (next != expected.size && size < progress.minimum)) {
            return Err(Error::Range);
        }
        progress.offset = next;
        let target = if close {
            self.target.close(expected.digest)?
        } else {
            self.target
        };
        let range = if size == 0 {
            None
        } else {
            let last = next.checked_sub(1).ok_or(Error::Range)?;
            Some(Target::build(format_args!("{start}-{last}"))?)
        };
        Ok(Chunk {
            target,
            range,
            progress,
        })
    }
}

impl Progress {
    pub fn final_digest(&self) -> Option<Digest> {
        (self.offset == self.expected.size).then_some(self.expected.digest)
    }

    pub fn acknowledge<'a>(
        mut self,
        repo: Repository<'a>,
        previous: &Target,
        location: &str,
        range: &str,
        minimum: Option<u64>,
    ) -> Result<Upload<'a>, Error> {
        let end = range.strip_prefix("0-").ok_or(Error::Range)?;
        if end.is_empty()
            || (end.len() > 1 && end.starts_with('0'))
            || !end.bytes().all(|b| b.is_ascii_digit())
            || end.parse::<u64>().ok().and_then(|n| n.checked_add(1)) != Some(self.offset)
        {
            return Err(Error::Range);
        }
        let target = Target::session(repo, location, Some(previous))?;
        if let Some(minimum) = minimum {
            if minimum == 0 {
                return Err(Error::Range);
            }
            self.minimum = self.minimum.max(minimum);
        }
        Ok(Upload {
            repository: repo,
            target,
            progress: self,
        })
    }
}

impl fmt::Debug for Upload<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Upload")
            .field("offset", &self.offset())
            .field("size", &self.expected().size)
            .finish_non_exhaustive()
    }
}
