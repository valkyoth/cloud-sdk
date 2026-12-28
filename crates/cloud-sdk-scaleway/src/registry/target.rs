use alloc::string::String;
use core::fmt::{self, Write};

use cloud_sdk::transport::{MAX_HEADER_VALUE_BYTES, RequestTarget};
use cloud_sdk_sanitization::sanitize_string;

use crate::{endpoint::ReturnedUrl, identity::ResourceId};

use super::{Digest, Error, Repository};

// A returned session can include a confidential opaque state. Allocate once,
// never reallocate a copy and clear the whole capacity even on early returns.
pub(super) struct Target(String);

impl Target {
    pub fn build(args: fmt::Arguments<'_>) -> Result<Self, Error> {
        let mut target = Self(String::new());
        // Longest case: Location followed by an independently derived digest.
        target
            .0
            .try_reserve_exact(MAX_HEADER_VALUE_BYTES.saturating_add(96))
            .map_err(|_| Error::Limit)?;
        target.write_fmt(args).map_err(|_| Error::Limit)?;
        Ok(target)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn session(
        repo: Repository<'_>,
        value: &str,
        previous: Option<&Self>,
    ) -> Result<Self, Error> {
        let route = if let Some(https) = value.strip_prefix("https://") {
            let at = https.find('/').ok_or(Error::Location)?;
            https.get(at..).ok_or(Error::Location)?
        } else {
            value
        };
        let (path, query) = route
            .split_once('?')
            .map_or((route, None), |(path, q)| (path, Some(q)));
        let uuid = path
            .strip_prefix("/v2/")
            .and_then(|s| s.strip_prefix(repo.name()))
            .and_then(|s| s.strip_prefix("/blobs/uploads/"))
            .ok_or(Error::Location)?;
        let id = ResourceId::new(uuid).map_err(|_| Error::Location)?;
        let mut expected = Self::build(format_args!(
            "/v2/{}/blobs/uploads/{}",
            repo.name(),
            id.as_str()
        ))?;
        if let Some(previous) = previous
            && previous.as_str().split('?').next() != Some(expected.as_str())
        {
            return Err(Error::Location);
        }
        if let Some(query) = query {
            // No mount, from, digest, caller-supplied scope or ambiguous pairs.
            let state = query.strip_prefix("_state=").ok_or(Error::Location)?;
            let unpadded = state
                .strip_suffix("%3D%3D")
                .or_else(|| state.strip_suffix("%3D"))
                .unwrap_or(state);
            if unpadded.is_empty()
                || !unpadded
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            {
                return Err(Error::Location);
            }
            write!(expected, "?_state={state}").map_err(|_| Error::Limit)?;
        }
        expected.verify(repo, value)?;
        Ok(expected)
    }

    pub fn close(mut self, digest: Digest) -> Result<Self, Error> {
        let separator = if self.0.contains('?') { '&' } else { '?' };
        write!(self, "{separator}digest=sha256%3A").map_err(|_| Error::Limit)?;
        digest.write_hex(&mut self).map_err(|_| Error::Limit)?;
        Ok(self)
    }

    pub fn verify(&self, repo: Repository<'_>, value: &str) -> Result<(), Error> {
        let target = RequestTarget::new(self.as_str()).map_err(|_| Error::Location)?;
        let bound = repo
            .destination()
            .bind(target)
            .map_err(|_| Error::Location)?;
        if value == self.as_str() {
            return Ok(());
        }
        ReturnedUrl::new(value)
            .and_then(|url| url.verify_target(bound))
            .map_err(|_| Error::Location)
    }
}

impl Write for Target {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if self.0.len().saturating_add(text.len()) > self.0.capacity() {
            return Err(fmt::Error);
        }
        self.0.push_str(text);
        Ok(())
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        sanitize_string(&mut self.0);
    }
}
