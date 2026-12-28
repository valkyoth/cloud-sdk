use super::*;
use crate::wire::scalar::encode_u64;
use object::{Source, write};
use session::{Stamp, mark};

/// One confirmed part. Constructed only from a checked response or an
/// authenticated checkpoint bound to the exact upload.
#[derive(Debug)]
pub struct Part {
    pub(super) number: u16,
    pub(super) etag: Text,
    pub(super) checksum: Option<Checksum>,
}

impl Part {
    /// One-based sequential position.
    #[must_use]
    pub const fn number(&self) -> u16 {
        self.number
    }
    /// Strong part ETag without quote delimiters.
    #[must_use]
    pub fn etag(&self) -> &str {
        self.etag.as_str()
    }
    /// Individual part SHA-256 if available.
    #[must_use]
    pub const fn checksum(&self) -> Option<&Checksum> {
        self.checksum.as_ref()
    }
}

/// One single-use receipt. Record it before deriving another part.
#[derive(Debug)]
pub struct Receipt {
    part: Part,
    stamp: Stamp,
}

impl Receipt {
    fn new(d: &Data<'_>, etag: Text, checksum: Option<Checksum>) -> Result<Self> {
        let session = d.session.ok_or(Error::Scope)?;
        if session.plan.checksums == Checksums::CompositeSha256 && checksum.is_none() {
            return Err(Error::Integrity);
        }
        let number = session.next_part().ok_or(Error::Scope)?;
        Ok(Self {
            stamp: Stamp::new(d)?,
            part: Part {
                number,
                etag,
                checksum,
            },
        })
    }

    /// Inspect the validated part before recording.
    #[must_use]
    pub const fn part(&self) -> &Part {
        &self.part
    }
}

impl Session {
    fn part<'a>(
        &self,
        client: Storage<'a>,
        key: ObjectKey<'a>,
        number: u16,
        action: Action,
        length: u64,
    ) -> Result<Data<'a>> {
        self.ready(client)?;
        if Some(number) != self.next_part() {
            return Err(Error::Input);
        }
        if self.plan.range(number)?.length()? != length {
            return Err(Error::Integrity);
        }
        let intent = if self.replacing {
            Intent::Destroy
        } else {
            Intent::Write
        };
        let limit = if action == Action::UploadPart {
            0
        } else {
            16 * 1024
        };
        let mut d = client.plan(action, intent, Some(key), OK, limit)?;
        d.query("partNumber", encode_u64(u64::from(number))?.as_str())?;
        d.query("uploadId", self.id.as_str())?;
        Ok(d)
    }

    /// Upload exactly the next part, checking length before mutation.
    /// A possibly stored part requires explicit destructive replacement intent.
    pub fn upload_part<'a>(
        &'a mut self,
        client: Storage<'a>,
        number: u16,
        bytes: &'a [u8],
    ) -> Result<Request<'a, Receipt>> {
        let key = ObjectKey::new(self.key.as_str())?;
        let n = u64::try_from(bytes.len()).map_err(|_| Error::Limit)?;
        let mut d = self.part(client, key, number, Action::UploadPart, n)?;
        write::payload(
            &mut d,
            bytes,
            self.plan.checksums == Checksums::CompositeSha256,
        )?;
        let mut request = d.finish(|d, r| {
            let part = write::written(d, r)?;
            Receipt::new(d, part.etag, part.checksum)
        })?;
        mark(&mut self.attempt, &mut self.state, State::PartPending)?;
        request.data.session = Some(self);
        Ok(request)
    }

    /// Copy an exact byte interval from a separately pinned source. A source
    /// version or ETag is required and the returned part length is never guessed.
    pub fn upload_part_copy<'a>(
        &'a mut self,
        client: Storage<'a>,
        number: u16,
        source: Source<'a>,
        range: Range,
    ) -> Result<Request<'a, Receipt>> {
        let key = ObjectKey::new(self.key.as_str())?;
        let mut d = self.part(client, key, number, Action::UploadPartCopy, range.length()?)?;
        source.apply(&mut d)?;
        d.header("x-amz-copy-source-range", range.encode()?.as_str())?;
        let mut request = d.finish(|d, r| {
            let part = write::copied(d, r)?;
            Receipt::new(d, part.etag, part.checksum)
        })?;
        mark(&mut self.attempt, &mut self.state, State::PartPending)?;
        request.data.session = Some(self);
        Ok(request)
    }

    /// Advance exactly once. No external ETag list, unordered part,
    /// mismatched session or stale attempt can enter this ledger.
    pub fn record(&mut self, receipt: Receipt) -> Result<()> {
        receipt.stamp.verify(self)?;
        if self.state != State::PartPending || self.next_part() != Some(receipt.part.number) {
            return Err(Error::Scope);
        }
        self.parts.try_reserve(1)?;
        self.parts.push(receipt.part);
        self.replacing = false;
        self.state = State::Open;
        Ok(())
    }
}
