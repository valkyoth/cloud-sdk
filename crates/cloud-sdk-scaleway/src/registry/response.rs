use alloc::vec::Vec;
use core::fmt;

use cloud_sdk::{
    operation::{CheckedResponseGuard, PreparedRequest},
    transport::{ResponseBuffer, ResponseHeaders, TransportResponse},
};
use cloud_sdk_sanitization::sanitize_bytes;

use super::{
    Blob, Challenge, Digest, Error, Failure, Manifest, ManifestType, Operation, Upload, json,
    request::{Action, ERROR_BYTES, Plan},
    target::Target,
};

/// HEAD observations, not proof of content integrity. The protocol permits
/// metadata omissions; none of these fields is synthesized from the request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Metadata {
    /// Docker-Content-Digest, if present and consistent with any requested digest.
    pub digest: Option<Digest>,
    /// Content-Length of the representation, not a HEAD response body.
    pub size: Option<u64>,
    /// Negotiated manifest media type, if present on a manifest response.
    pub kind: Option<ManifestType>,
}

/// Bounded, digest-verified blob. Its bytes are cleared on drop.
pub struct BlobData {
    content: Blob,
    bytes: Vec<u8>,
}

impl BlobData {
    /// Returns the verified digest and size.
    #[must_use]
    pub const fn content(&self) -> Blob {
        self.content
    }

    /// Returns the exact received bytes, without decompression or extraction.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

impl Drop for BlobData {
    fn drop(&mut self) {
        sanitize_bytes(&mut self.bytes);
    }
}

impl fmt::Debug for BlobData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BlobData")
            .field("size", &self.content.size)
            .finish_non_exhaustive()
    }
}

// Capture the small, checked header subset before moving response storage
// into the neutral checked guard. Body decoders never see unchecked success data.
pub(super) struct Facts {
    metadata: Metadata,
    location: Option<Target>,
    range: Option<Target>,
    minimum: Option<u64>,
}

impl Facts {
    fn location(&self) -> Result<&str, Error> {
        self.location
            .as_ref()
            .map(Target::as_str)
            .ok_or(Error::Location)
    }
}

pub(super) fn admit<'buffer>(
    plan: &Plan<'_>,
    prepared: PreparedRequest<'_>,
    mut response: ResponseBuffer<'buffer>,
) -> Result<(Facts, CheckedResponseGuard<'buffer>), Failure> {
    let status = response
        .with_response(|r| r.status())
        .map_err(|_| Failure::possibly_sent(Error::Transport))?;
    let failed = |error| Failure::response_started_with_status(status, error);
    prepared
        .apply_response_metadata_policy(&mut response)
        .map_err(|_| failed(Error::Policy))?;
    let facts = response
        .with_response(|r| capture(plan, r))
        .map_err(|_| failed(Error::Transport))?
        .map_err(failed)?;
    let checked = prepared
        .validate_response(response)
        .map_err(|_| failed(Error::Policy))?;
    Ok((facts, checked))
}

fn field<'a>(headers: &'a ResponseHeaders<'_>, name: &str) -> Result<Option<&'a str>, Error> {
    headers
        .get(name)
        .map(|h| core::str::from_utf8(h.value()).map_err(|_| Error::Header))
        .transpose()
}

fn integer(value: &str) -> Result<u64, Error> {
    if !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Header);
    }
    value.parse().map_err(|_| Error::Header)
}

fn capture(plan: &Plan<'_>, response: TransportResponse<'_, '_>) -> Result<Facts, Error> {
    let op = plan.action.operation();
    let headers = response.headers();
    let status = response.status();
    let header = |name| field(headers, name);
    if headers.get("link").is_some() || (300..400).contains(&status.get()) {
        return Err(Error::Location);
    }
    if header("content-encoding")?.is_some_and(|s| !s.eq_ignore_ascii_case("identity"))
        || headers.get("content-range").is_some()
    {
        return Err(Error::Header);
    }
    let challenge = header("www-authenticate")?
        .map(|s| {
            if status.get() != 401 {
                return Err(Error::Challenge);
            }
            Challenge::validate(plan.repo, s, op.is_write())
        })
        .transpose()?;
    let location = header("location")?;
    if location.is_some() && (!op.is_write() || status != op.status()) {
        return Err(Error::Location);
    }
    let size = header("content-length")?.map(integer).transpose()?;
    let actual = u64::try_from(response.body().len()).map_err(|_| Error::Limit)?;
    if (op.head() && actual != 0) || (!op.head() && size.is_some_and(|len| len != actual)) {
        return Err(Error::Size);
    }
    let media = response
        .content_type()
        .map_err(|_| Error::Media)?
        .map(|ct| ct.as_content_type().essence());
    if status != op.status() {
        let code = if status.is_error()
            && response.body().len() <= ERROR_BYTES
            && media.is_none_or(|value| value.eq_ignore_ascii_case("application/json"))
        {
            json::first_code(response.body())
        } else {
            None
        };
        return Err(Error::Rejected { code, challenge });
    }
    let kind = if matches!(op, Operation::GetManifest | Operation::HeadManifest) {
        media.map(ManifestType::from_essence).transpose()?
    } else {
        None
    };
    let digest = header("docker-content-digest")?
        .map(str::parse::<Digest>)
        .transpose()?;
    if let Some(value) = digest {
        value.check(plan.action.expected_digest())?;
    }
    let range = header("range")?;
    let minimum = header("oci-chunk-min-length")?.map(integer).transpose()?;
    let uuid = header("docker-upload-uuid")?;
    if matches!(op, Operation::StartUpload | Operation::AppendChunk) {
        if let Some(id) = uuid
            && location.and_then(|s| s.split('?').next()?.rsplit('/').next()) != Some(id)
        {
            return Err(Error::Location);
        }
        if op == Operation::StartUpload && range.is_some_and(|r| r != "0-0") {
            return Err(Error::Range);
        }
    } else if range.is_some() || minimum.is_some() {
        return Err(Error::Header);
    }
    Ok(Facts {
        metadata: Metadata { digest, size, kind },
        location: location
            .map(|s| Target::build(format_args!("{s}")))
            .transpose()?,
        range: range
            .map(|s| Target::build(format_args!("{s}")))
            .transpose()?,
        minimum,
    })
}

pub(super) type Decode<'a, R> = fn(Plan<'a>, Facts, &[u8]) -> Result<R, Error>;

pub(super) fn check(_: Plan<'_>, _: Facts, _: &[u8]) -> Result<(), Error> {
    Ok(())
}

pub(super) fn metadata(_: Plan<'_>, facts: Facts, _: &[u8]) -> Result<Metadata, Error> {
    Ok(facts.metadata)
}

pub(super) fn blob(plan: Plan<'_>, facts: Facts, bytes: &[u8]) -> Result<BlobData, Error> {
    let Action::GetBlob(expected, _, size) = plan.action else {
        return Err(Error::Policy);
    };
    let content = Blob::of(bytes)?;
    if size.is_some_and(|expected| expected != content.size) {
        return Err(Error::Size);
    }
    content.digest.check(Some(expected))?;
    content.digest.check(facts.metadata.digest)?;
    let mut owned = Vec::new();
    owned
        .try_reserve_exact(bytes.len())
        .map_err(|_| Error::Limit)?;
    owned.extend_from_slice(bytes);
    Ok(BlobData {
        content,
        bytes: owned,
    })
}

pub(super) fn manifest(plan: Plan<'_>, facts: Facts, bytes: &[u8]) -> Result<Manifest, Error> {
    let manifest = Manifest::parse(facts.metadata.kind.ok_or(Error::Media)?, bytes)?;
    let digest = manifest.content().digest;
    digest.check(plan.action.expected_digest())?;
    digest.check(facts.metadata.digest)?;
    Ok(manifest)
}

pub(super) fn upload<'a>(plan: Plan<'a>, facts: Facts, _: &[u8]) -> Result<Upload<'a>, Error> {
    let location = facts.location()?;
    match plan.action {
        Action::Start(blob) => Upload::start(plan.repo, blob, location, facts.minimum),
        Action::Append(progress) => {
            let range = facts.range.as_ref().ok_or(Error::Range)?;
            progress.acknowledge(
                plan.repo,
                &plan.target,
                location,
                range.as_str(),
                facts.minimum,
            )
        }
        _ => Err(Error::Policy),
    }
}

pub(super) fn published(plan: Plan<'_>, facts: Facts, _: &[u8]) -> Result<Blob, Error> {
    let location = facts.location()?;
    let (path, blob) = match plan.action {
        Action::Finish(blob) => ("blobs", blob),
        Action::Publish(_, blob) => {
            if plan.target.verify(plan.repo, location).is_ok() {
                return Ok(blob);
            }
            ("manifests", blob)
        }
        _ => return Err(Error::Policy),
    };
    let expected = Target::build(format_args!(
        "/v2/{}/{path}/{}",
        plan.repo.name(),
        blob.digest
    ))?;
    expected.verify(plan.repo, location)?;
    Ok(blob)
}
