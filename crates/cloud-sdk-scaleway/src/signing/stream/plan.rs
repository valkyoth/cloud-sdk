use cloud_sdk::transport::{MAX_STREAM_BYTES, MAX_STREAM_CHUNK_BYTES, MAX_STREAM_CHUNKS};
use core::fmt::Write;

use super::super::{SigningError, crypto::HEX_BYTES, headers::Headers, text::Text};

pub(super) const CHUNK_FIELD: &str = ";chunk-signature=";
pub(super) const CHECKSUM: &str = "x-amz-checksum-sha256";
pub(super) const TRAILER_FIELD: &str = "x-amz-trailer-signature:";

/// Explicit AWS wire profile for a compatible S3 object PUT.
///
/// There is no unsigned streaming fallback. Verify availability on the
/// intended service before choosing a chunked profile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StreamingVariant {
    /// Chain a signature for each data chunk and the final zero chunk.
    Signed,
    /// Also compute and sign a trailing base64 SHA-256 checksum.
    SignedSha256Trailer,
}

#[derive(Clone, Copy)]
pub(in crate::signing) struct Plan {
    pub(super) chunk_size: usize,
    pub(super) variant: StreamingVariant,
    decoded: usize,
    pub(super) encoded: u64,
}

impl Plan {
    pub(super) fn new(
        decoded: usize,
        chunk_size: usize,
        variant: StreamingVariant,
    ) -> Result<Self, SigningError> {
        if !(8192..=MAX_STREAM_CHUNK_BYTES).contains(&chunk_size) {
            return Err(SigningError::Limit);
        }
        let count = decoded.checked_div(chunk_size).ok_or(SigningError::Limit)?;
        let last = decoded.checked_rem(chunk_size).ok_or(SigningError::Limit)?;
        let count = u64::try_from(count).map_err(|_| SigningError::Limit)?;
        if count.saturating_add(u64::from(last != 0)).saturating_add(1)
            > u64::from(MAX_STREAM_CHUNKS)
        {
            return Err(SigningError::Limit);
        }

        // Every frame has a hex length, signed prefix, and two CRLFs. The
        // final frame inserts any trailer lines before its second CRLF.
        let mut encoded = u64::try_from(decoded)
            .map_err(|_| SigningError::Limit)?
            .saturating_add(count.saturating_mul(overhead(chunk_size)?))
            .saturating_add(overhead(0)?);
        if last != 0 {
            encoded = encoded.saturating_add(overhead(last)?);
        }
        if variant == StreamingVariant::SignedSha256Trailer {
            const TRAILER: usize =
                CHECKSUM.len() + 1 + 44 + 2 + TRAILER_FIELD.len() + HEX_BYTES + 2;
            encoded =
                encoded.saturating_add(u64::try_from(TRAILER).map_err(|_| SigningError::Limit)?);
        }
        if encoded > MAX_STREAM_BYTES {
            return Err(SigningError::Limit);
        }
        Ok(Self {
            chunk_size,
            variant,
            decoded,
            encoded,
        })
    }

    pub(in crate::signing) fn add_headers(
        self,
        headers: &mut Headers<'_>,
    ) -> Result<&'static str, SigningError> {
        let marker = match self.variant {
            StreamingVariant::Signed => "STREAMING-AWS4-HMAC-SHA256-PAYLOAD",
            StreamingVariant::SignedSha256Trailer => {
                if headers
                    .entries()
                    .iter()
                    .any(|entry| entry.name().eq_ignore_ascii_case(CHECKSUM))
                {
                    return Err(SigningError::Header);
                }
                headers.fixed("x-amz-trailer", CHECKSUM)?;
                "STREAMING-AWS4-HMAC-SHA256-PAYLOAD-TRAILER"
            }
        };
        let mut decoded = Text::new(20)?;
        let mut encoded = Text::new(20)?;
        write!(decoded, "{}", self.decoded)?;
        write!(encoded, "{}", self.encoded)?;
        headers.fixed("content-encoding", "aws-chunked")?;
        headers.fixed("x-amz-content-sha256", marker)?;
        headers.generate("content-length", encoded)?;
        headers.generate("x-amz-decoded-content-length", decoded)?;
        Ok(marker)
    }
}

fn overhead(size: usize) -> Result<u64, SigningError> {
    let digits = size.checked_ilog(16).unwrap_or(0).saturating_add(1);
    const FRAMING: usize = CHUNK_FIELD.len() + HEX_BYTES + 4;
    Ok(u64::try_from(FRAMING)
        .map_err(|_| SigningError::Limit)?
        .saturating_add(u64::from(digits)))
}
