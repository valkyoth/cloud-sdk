use super::*;
use crate::{endpoint::ReturnedUrl, wire::scalar::encode_u64};
use object::{ETag, WriteCondition};
use session::{Stamp, mark};
use sha2::{Digest, Sha256};
use xml::opt;

/// Verified completion result. No response URL is exposed as a new authority.
#[derive(Debug)]
pub struct Completed {
    /// Strong, unquoted multipart ETag; not a full-object MD5.
    pub etag: Text,
    /// Optional final version.
    pub version: Option<Text>,
    /// Confirmed composite checksum in the selected SHA-256 profile.
    pub composite: Option<Text>,
}

/// A terminal response requiring explicit acceptance by its original ledger.
#[must_use]
#[derive(Debug)]
pub struct Terminal {
    stamp: Stamp,
    completed: Option<Completed>,
}

const COMPLETE: F<'_> = F::record(
    "CompleteMultipartUpload",
    &[F::record(
        "Part",
        &[
            F::text("PartNumber"),
            F::text("ETag"),
            opt("ChecksumSHA256"),
        ],
    )
    .occurs(Occurs::OneOrMore)],
);
const RESULT: F<'_> = F::record(
    "CompleteMultipartUploadResult",
    &[
        opt("Location"),
        F::text("Bucket"),
        F::text("Key"),
        F::text("ETag"),
        opt("ChecksumSHA256"),
        opt("ChecksumType"),
    ],
);

impl Session {
    /// Compute the Base64 SHA-256 of concatenated raw part SHA-256 values,
    /// followed by the decimal count. Never substitute this for a full hash.
    pub fn composite(&self) -> Result<Text> {
        if self.plan.checksums != Checksums::CompositeSha256 || self.next_part().is_some() {
            return Err(Error::Input);
        }
        let mut hash = Sha256::new();
        for p in &self.parts {
            hash.update(p.checksum.as_ref().ok_or(Error::Integrity)?.bytes());
        }
        let mut result = Build::new(56);
        write!(
            result,
            "{}-{}",
            Checksum::finish(hash).base64()?.as_str(),
            self.plan.count
        )?;
        Ok(result.0)
    }

    fn manifest(&self) -> Result<Text> {
        if self.parts.len() != usize::from(self.plan.count) {
            return Err(Error::Input);
        }
        let mut doc = Document::new("CompleteMultipartUpload")?;
        for (i, p) in self.parts.iter().enumerate() {
            if usize::from(p.number) != i.saturating_add(1) {
                return Err(Error::Integrity);
            }
            doc.start("Part")?;
            doc.number("PartNumber", u32::from(p.number))?;
            let mut quoted = Build::new(258);
            write!(quoted, "\"{}\"", p.etag.as_str())?;
            doc.leaf("ETag", quoted.0.as_str())?;
            if self.plan.checksums == Checksums::CompositeSha256 {
                doc.leaf(
                    "ChecksumSHA256",
                    p.checksum
                        .as_ref()
                        .ok_or(Error::Integrity)?
                        .base64()?
                        .as_str(),
                )?;
            }
            doc.end()?;
        }
        doc.finish(COMPLETE)
    }

    /// Transition to pending completion. No second completion or automatic
    /// abort is allowed while delivery is uncertain.
    pub fn complete_multipart_upload<'a>(
        &'a mut self,
        client: Storage<'a>,
        condition: WriteCondition<'_>,
    ) -> Result<Request<'a, Terminal>> {
        self.ready(client)?;
        let key = ObjectKey::new(self.key.as_str())?;
        let mut d = client.plan(
            Action::CompleteMultipartUpload,
            Intent::Write,
            Some(key),
            OK,
            64 * 1024,
        )?;
        d.query("uploadId", self.id.as_str())?;
        d.retain(&["x-amz-version-id", "x-amz-server-side-encryption"])?;
        condition.apply(&mut d)?;
        d.header(
            "x-amz-mp-object-size",
            encode_u64(self.plan.length)?.as_str(),
        )?;
        if self.plan.checksums == Checksums::CompositeSha256 {
            d.header("x-amz-checksum-type", "COMPOSITE")?;
        }
        d.document("application/xml", self.manifest()?)?;
        let mut request = d.finish(|data, r| {
            let session = data.session.ok_or(Error::Scope)?;
            xml::document(r.body(), RESULT, |root| {
                identity(data, root)?;
                if let Some(location) = xml::optional(root, "Location")? {
                    let path = data.client.route(Action::GetObject, data.key)?;
                    let target = data.client.checked_target(&path)?;
                    let expected = data
                        .client
                        .destination
                        .bind(target)
                        .map_err(|_| Error::Scope)?;
                    ReturnedUrl::new(location.as_str())
                        .and_then(|u| u.verify_target(expected))
                        .map_err(|_| Error::Scope)?;
                }
                let etag = xml::required(root, "ETag")?;
                let tag = ETag::new(etag.as_str()).map_err(|_| Error::Response)?;
                let count = tag.as_str().rsplit_once('-').ok_or(Error::Integrity)?.1;
                if count != encode_u64(u64::from(session.plan.count))?.as_str() {
                    return Err(Error::Integrity);
                }
                let composite = xml::optional(root, "ChecksumSHA256")?;
                if let Some(kind) = xml::optional(root, "ChecksumType")?
                    && kind.as_str() != "COMPOSITE"
                {
                    return Err(Error::Integrity);
                }
                if (session.plan.checksums == Checksums::CompositeSha256 || composite.is_some())
                    && composite.as_ref() != Some(&session.composite()?)
                {
                    return Err(Error::Integrity);
                }
                Ok(Terminal {
                    stamp: Stamp::new(data)?,
                    completed: Some(Completed {
                        etag: Text::copy(tag.as_str())?,
                        version: header(r, "x-amz-version-id")?.map(Text::copy).transpose()?,
                        composite,
                    }),
                })
            })
        })?;
        mark(&mut self.attempt, &mut self.state, State::CompletionPending)?;
        request.data.session = Some(self);
        Ok(request)
    }

    /// Explicit destructive cleanup of an open upload. No implicit retries.
    pub fn abort_multipart_upload<'a>(
        &'a mut self,
        client: Storage<'a>,
    ) -> Result<Request<'a, Terminal>> {
        self.ready(client)?;
        let mut d = client.plan(
            Action::AbortMultipartUpload,
            Intent::Destroy,
            Some(ObjectKey::new(self.key.as_str())?),
            DELETED,
            0,
        )?;
        d.query("uploadId", self.id.as_str())?;
        let mut request = d.finish(|d, _| {
            Ok(Terminal {
                stamp: Stamp::new(d)?,
                completed: None,
            })
        })?;
        mark(&mut self.attempt, &mut self.state, State::AbortPending)?;
        request.data.session = Some(self);
        Ok(request)
    }

    /// Accept a checked terminal response. Some is completed; None is aborted.
    pub fn confirm(&mut self, terminal: Terminal) -> Result<Option<Completed>> {
        terminal.stamp.verify(self)?;
        self.state = match (self.state, terminal.completed.is_some()) {
            (State::CompletionPending, true) => State::Completed,
            (State::AbortPending, false) => State::Aborted,
            _ => return Err(Error::Scope),
        };
        Ok(terminal.completed)
    }
}
