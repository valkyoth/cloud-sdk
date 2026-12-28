use super::{CockpitAuth, DataError, DataTransfer};
use alloc::vec::Vec;
use cloud_sdk::transport::{
    AsyncStreamSource, BlockingStreamSource, BoundTransport, HeaderValue, PreparedTransfer,
    RequestHeader, StreamRead, StreamReplayability, TransferAuthorization,
};
#[cfg(feature = "sigv4")]
use {
    crate::signing::{SignedBody, SignedRequest, SignedStream, WireHead},
    cloud_sdk::{
        authentication::UnixTime,
        transport::{
            EndpointIdentity, RequestHeaders, StreamFraming, StreamPolicy, TransportRequest,
        },
    },
};

pub(super) enum Proof<'a> {
    Token(TransferAuthorization<'a>),
    #[cfg(feature = "sigv4")]
    Signed(SignedRequest<'a>, UnixTime),
    #[cfg(feature = "sigv4")]
    Stream(SignedStream<'a>, UnixTime),
}

impl<'a> Proof<'a> {
    pub(super) fn token(mode: CockpitAuth, bytes: &'a [u8]) -> Result<Self, DataError> {
        let value = core::str::from_utf8(bytes).map_err(|_| DataError::Encoding)?;
        let value = HeaderValue::new(value).map_err(|_| DataError::Encoding)?;
        Ok(Self::Token(match mode {
            CockpitAuth::Token => TransferAuthorization::Named {
                name: "X-Token",
                value,
            },
            CockpitAuth::Basic | CockpitAuth::Bearer => TransferAuthorization::Authorization(value),
        }))
    }

    pub(super) fn open<'w>(
        &'w mut self,
        call: &DataTransfer<'w>,
        transport: &impl BoundTransport,
        fields: &'w mut Vec<RequestHeader<'w>>,
    ) -> Result<(PreparedTransfer<'w>, Body<'w>), DataError> {
        let destination = call.bound.destination();
        destination
            .verify_transport(transport)
            .map_err(DataError::Endpoint)?;
        let endpoint = destination.identity();
        #[cfg(not(feature = "sigv4"))]
        let _ = fields;
        match self {
            Self::Token(auth) => {
                let request = call.request.transport_request();
                let transfer =
                    PreparedTransfer::new(endpoint, request.with_body(&[]), *auth, call.policy)
                        .map_err(DataError::Transport)?;
                Ok((transfer, Body::plain(request.body())))
            }
            #[cfg(feature = "sigv4")]
            Self::Signed(signed, utc) => {
                let (head, bytes) = signed.open(endpoint, *utc).map_err(DataError::Signing)?;
                let transfer = signed_head(head, call, fields, None)?;
                Ok((transfer, Body::plain(bytes)))
            }
            #[cfg(feature = "sigv4")]
            Self::Stream(signed, utc) => {
                let encoded = signed.encoded_len();
                let (head, body) = signed.open(endpoint, *utc).map_err(DataError::Signing)?;
                let transfer = signed_head(head, call, fields, Some(encoded))?;
                Ok((
                    transfer,
                    Body {
                        bytes: &[],
                        signed: Some(body),
                    },
                ))
            }
        }
    }
}

#[cfg(feature = "sigv4")]
fn signed_head<'a>(
    head: WireHead<'a>,
    call: &DataTransfer<'a>,
    fields: &'a mut Vec<RequestHeader<'a>>,
    encoded: Option<u64>,
) -> Result<PreparedTransfer<'a>, DataError> {
    if head.endpoint() != call.bound.destination().identity()
        || head.method() != call.request.transport_request().method()
        || head.target() != call.bound.target()
    {
        return Err(DataError::Operation);
    }
    let mut host = None;
    let mut length = None;
    let mut authorization = None;
    fields
        .try_reserve_exact(head.headers().len())
        .map_err(|_| DataError::Encoding)?;
    for field in head.headers() {
        let name = field.name();
        let value = field.value();
        if name.eq_ignore_ascii_case("host") {
            host = Some(value);
        } else if name.eq_ignore_ascii_case("authorization") {
            authorization = Some(HeaderValue::new(value).map_err(|_| DataError::Encoding)?);
        } else if name.eq_ignore_ascii_case("content-length") {
            length = Some(value);
        } else {
            fields.push(RequestHeader::sensitive(name, value).map_err(|_| DataError::Field)?);
        }
    }
    check_automatic_headers(head.endpoint(), host, length, encoded)?;
    let policy = if let Some(len) = encoded {
        StreamPolicy::new(
            call.policy.kind(),
            StreamFraming::Declared(len),
            call.policy.sink_mode(),
            call.policy.limits(),
        )
        .map_err(|_| DataError::Stream)?
    } else {
        call.policy
    };
    let request = TransportRequest::new(head.method(), head.target())
        .with_headers(RequestHeaders::new(fields).map_err(|_| DataError::Field)?);
    let auth = TransferAuthorization::Authorization(authorization.ok_or(DataError::Field)?);
    PreparedTransfer::new(head.endpoint(), request, auth, policy).map_err(DataError::Transport)
}

// The adapter derives these fields. Its wire values must be identical to
// the signer's, including the canonical decimal spelling of the length.
#[cfg(feature = "sigv4")]
fn check_automatic_headers(
    endpoint: EndpointIdentity<'_>,
    host: Option<&str>,
    length: Option<&str>,
    encoded: Option<u64>,
) -> Result<(), DataError> {
    let matches = match (length, encoded) {
        (None, None) => true,
        (Some(text), Some(n)) => !text.starts_with(['+', '0']) && text.parse::<u64>() == Ok(n),
        _ => false,
    };
    if endpoint.effective_port() != 443 || host != Some(endpoint.host()) || !matches {
        return Err(DataError::Field);
    }
    Ok(())
}

// For signed inputs the source is inseparable from the signer's handoff.
// There is deliberately no constructor accepting replacement bytes.
pub(super) struct Body<'a> {
    bytes: &'a [u8],
    #[cfg(feature = "sigv4")]
    signed: Option<SignedBody<'a>>,
}

impl<'a> Body<'a> {
    fn plain(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            #[cfg(feature = "sigv4")]
            signed: None,
        }
    }

    fn read(&mut self, output: &mut [u8]) -> Result<StreamRead, DataError> {
        #[cfg(feature = "sigv4")]
        if let Some(signed) = &mut self.signed {
            return BlockingStreamSource::read_chunk(signed, output).map_err(DataError::Signing);
        }
        if self.bytes.is_empty() {
            return Ok(StreamRead::End);
        }
        if output.is_empty() {
            return Err(DataError::Stream);
        }
        let len = self.bytes.len().min(output.len());
        let (prefix, rest) = self.bytes.split_at(len);
        output
            .get_mut(..len)
            .ok_or(DataError::Stream)?
            .copy_from_slice(prefix);
        self.bytes = rest;
        Ok(StreamRead::Chunk(len))
    }
}

impl BlockingStreamSource for Body<'_> {
    type Error = DataError;
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    fn read_chunk(&mut self, output: &mut [u8]) -> Result<StreamRead, DataError> {
        self.read(output)
    }
}

impl AsyncStreamSource for Body<'_> {
    type Error = DataError;
    fn replayability(&self) -> StreamReplayability<'_> {
        StreamReplayability::NotReplayable
    }
    async fn read_chunk<'b>(&'b mut self, output: &'b mut [u8]) -> Result<StreamRead, DataError> {
        self.read(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "sigv4")]
    #[test]
    fn signed_automatic_fields_cannot_change_when_derived_by_the_adapter() {
        use cloud_sdk::transport::EndpointScheme;
        let host = "s3.fr-par.scw.cloud";
        let endpoint = |port| {
            EndpointIdentity::new(EndpointScheme::Https, host, port, "/")
                .unwrap_or_else(|_| unreachable!())
        };
        for (port, authority, length, encoded) in [
            (8443, Some(host), None, None),
            (443, None, None, None),
            (443, Some("invalid.example"), None, None),
            (443, Some(host), None, Some(4)),
            (443, Some(host), Some("4"), None),
            (443, Some(host), Some("4"), Some(8)),
            (443, Some(host), Some("+4"), Some(4)),
            (443, Some(host), Some("04"), Some(4)),
            (443, Some(host), Some("4x"), Some(4)),
        ] {
            assert_eq!(
                check_automatic_headers(endpoint(port), authority, length, encoded),
                Err(DataError::Field)
            );
        }
    }

    #[test]
    fn prepared_source_is_not_replayable_and_empty_scratch_cannot_advance() {
        let mut body = Body::plain(b"data");
        assert_eq!(
            BlockingStreamSource::replayability(&body),
            StreamReplayability::NotReplayable
        );
        assert_eq!(
            AsyncStreamSource::replayability(&body),
            StreamReplayability::NotReplayable
        );
        assert_eq!(body.read(&mut []), Err(DataError::Stream));
        let mut bytes = [0; 4];
        assert_eq!(body.read(&mut bytes), Ok(StreamRead::Chunk(4)));
        assert_eq!(bytes, *b"data");
        assert_eq!(body.read(&mut []), Ok(StreamRead::End));
        for invalid in [b"\xff".as_slice(), b"x\r\n"] {
            assert_eq!(
                Proof::token(CockpitAuth::Token, invalid).err(),
                Some(DataError::Encoding)
            );
        }
    }
}
