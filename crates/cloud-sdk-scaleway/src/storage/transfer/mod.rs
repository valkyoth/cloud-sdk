use super::{Action, Approved, Checksum, Error, Result, execute::xml_media, text::Build};
use crate::signing::WireHeader;
use cloud_sdk::{
    authentication::UnixTime,
    operation::CostPermit,
    transport::{
        MAX_STREAM_CHUNK_BYTES, MAX_STREAM_CHUNKS, MAX_STREAM_OBSERVATIONS, StreamFraming,
        StreamKind, StreamLimits, StreamPolicy, StreamSinkMode,
    },
};
use core::fmt::Write;

mod complete;
mod download;
mod ranged;
mod upload;

pub use ranged::RangedDownload;
pub use upload::{SigningSnapshot, StorageClock, UploadEncoding, UploadStream};

fn policy(length: u64, kind: StreamKind, chunk: usize) -> Result<StreamPolicy> {
    let sink = if kind == StreamKind::FiniteUpload {
        StreamSinkMode::Direct
    } else {
        StreamSinkMode::Transactional
    };
    let limits = StreamLimits::new(
        length.max(1),
        chunk.min(MAX_STREAM_CHUNK_BYTES),
        MAX_STREAM_CHUNKS,
        MAX_STREAM_OBSERVATIONS,
        8,
    )
    .map_err(|_| Error::Limit)?;
    StreamPolicy::new(kind, StreamFraming::Declared(length), sink, limits).map_err(|_| Error::Limit)
}

impl<T> Approved<'_, T> {
    /// Issue one bearer URL for a GET, HEAD, PUT or individual upload part.
    /// The recipient must send the returned signed headers. Issuance spends
    /// local authority; the URL itself may be reused until expiry.
    pub fn with_presigned<R>(
        self,
        access: SigningSnapshot<'_>,
        seconds: u32,
        share: impl FnOnce(&str, &[WireHeader<'_>]) -> R,
    ) -> Result<R> {
        if !matches!(
            self.0.action(),
            Action::GetObject | Action::HeadObject | Action::PutObject | Action::UploadPart
        ) {
            return Err(Error::Unsupported);
        }
        let clock = access.clock.now();
        let now = UnixTime::from_seconds(clock.as_seconds());
        let deadline = now
            .as_seconds()
            .checked_add(u64::from(seconds))
            .ok_or(Error::Consent)?;
        if deadline > self.1.validity.expires_at().as_seconds() {
            return Err(Error::Consent);
        }
        let d = &self.0.data;
        let mut headers = d.entries()?;
        // C9 regenerates the signed PUT checksum over the exact same bytes.
        headers.retain(|h| !h.name().eq_ignore_ascii_case("x-amz-checksum-sha256"));
        let errors = xml_media()?;
        let bound = Checksum::of(d.body());
        let plan = d.snapshot_body(&headers, &errors, bound.bytes())?;
        let mut context = Build::new(100);
        write!(context, "s3:share:sha256:{}:{seconds}", d.body().len())?;
        let mut digest = [0; 32];
        let binding = self.context(context.0.as_str())?;
        let fingerprint = self.fingerprint(plan, &mut digest, &binding)?;
        let mut permit =
            CostPermit::new(fingerprint.subject(), clock).map_err(|_| Error::Consent)?;
        let prepared = d.snapshot(&headers, &errors)?;
        let observed = access.clock.credential_time();
        let mut lease = access
            .credentials
            .reserve_dispatch(d.client.credential_scope()?, observed)
            .map_err(|_| Error::Signing)?;
        let result = (|| {
            let signed = lease
                .presign(prepared, observed, now, seconds)
                .map_err(|_| Error::Signing)?;
            let dispatch = access.clock.now();
            let now = UnixTime::from_seconds(dispatch.as_seconds());
            let (head, _) = signed
                .open(d.client.endpoint(), now)
                .map_err(|_| Error::Signing)?;
            let attempt = permit.begin(dispatch).map_err(|_| Error::Consent)?;
            let result = signed
                .with_presigned_url(now, |url| share(url, head.headers()))
                .map_err(|_| Error::Signing)?;
            attempt.complete_applied();
            Ok(result)
        })();
        // Keep the generation reserved through the local sharing callback.
        lease.complete();
        result
    }
}
