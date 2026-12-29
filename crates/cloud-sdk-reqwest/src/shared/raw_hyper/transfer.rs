use super::*;
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme, TransferAuthorization};
use http::header::{ACCEPT_ENCODING, CONTENT_ENCODING, TRANSFER_ENCODING};

impl RawHyperClient {
    // Raw link-local and HTTPS builders share a client type. Check the real
    // destination even when the caller provides a matching HTTP identity.
    pub(crate) fn check_authorized_target(
        &self,
        expected: EndpointIdentity<'_>,
    ) -> Result<(), RawHttpError> {
        let actual = self
            .endpoint
            .identity()
            .map_err(|_| RawHttpError::TargetRejected)?;
        if actual != expected {
            return Err(RawHttpError::TargetRejected);
        }
        if actual.scheme() != EndpointScheme::Https {
            #[cfg(test)]
            if super::super::authentication::is_numeric_loopback(actual.host()) {
                return Ok(());
            }
            return Err(RawHttpError::TargetRejected);
        }
        Ok(())
    }

    pub(super) fn check_prepared_target(
        &self,
        expected: EndpointIdentity<'_>,
    ) -> Result<(), RawHttpError> {
        // PreparedTransfer is HTTPS-only. Unit tests use the same host, port
        // and path on a numeric loopback fixture over the test-only connector.
        #[cfg(test)]
        let expected = if self.endpoint.identity().is_ok_and(|actual| {
            actual.scheme() == EndpointScheme::Http
                && super::super::authentication::is_numeric_loopback(actual.host())
        }) {
            EndpointIdentity::new(
                EndpointScheme::Http,
                expected.host(),
                expected.effective_port(),
                expected.base_path(),
            )
            .map_err(|_| RawHttpError::TargetRejected)?
        } else {
            expected
        };
        self.check_authorized_target(expected)
    }

    pub(super) fn prepare_transfer(
        &self,
        request: TransportRequest<'_>,
        authorization: TransferAuthorization<'_>,
    ) -> Result<http::Request<RequestBody>, RawTransportFailure> {
        let mut prepared = self.prepare_request(request, None)?;
        let fields = prepared.headers_mut();
        let rejected = || TransportFailure::not_sent(RawHttpError::HeaderRejected);
        let credential = match authorization {
            TransferAuthorization::PresignedQuery => None,
            TransferAuthorization::Authorization(value) => Some((AUTHORIZATION, value)),
            TransferAuthorization::Named { name, value } => Some((
                HeaderName::from_bytes(name.as_bytes()).map_err(|_| rejected())?,
                value,
            )),
        };
        if let Some((name, value)) = credential {
            if fields.contains_key(&name) {
                return Err(rejected());
            }
            let protected = super::super::sensitive_header_value(value.as_str().as_bytes())
                .map_err(|_| rejected())?;
            fields.insert(name, protected);
        }
        if !fields.contains_key(ACCEPT_ENCODING) {
            fields.insert(ACCEPT_ENCODING, HeaderValue::from_static("identity"));
        }
        // Signed companion fields can themselves contain temporary credentials.
        for value in fields.values_mut() {
            value.set_sensitive(true);
        }
        Ok(prepared)
    }
}

pub(super) fn identity_framing(headers: &http::HeaderMap) -> Result<Option<u64>, RawHttpError> {
    if headers
        .get(CONTENT_ENCODING)
        .is_some_and(|v| !v.as_bytes().eq_ignore_ascii_case(b"identity"))
    {
        return Err(RawHttpError::InvalidResponseHeader);
    }
    let length = super::super::raw::declared_content_length(headers)?;
    if headers
        .get(TRANSFER_ENCODING)
        .is_some_and(|v| !v.as_bytes().eq_ignore_ascii_case(b"chunked") || length.is_some())
    {
        return Err(RawHttpError::InvalidNoBodyFraming);
    }
    Ok(length)
}

pub(super) fn check_upload_head(
    status: StatusCode,
    fields: &http::HeaderMap,
) -> Result<(), RawHttpError> {
    if (300..400).contains(&status.get()) {
        return Err(RawHttpError::InvalidStatus);
    }
    let length = identity_framing(fields)?;
    let chunked = fields.contains_key(TRANSFER_ENCODING);
    if status.get() == 204 {
        if chunked || length.is_some() {
            return Err(RawHttpError::InvalidNoBodyFraming);
        }
    } else if status.get() >= 200 && length.is_none() && !chunked {
        return Err(RawHttpError::InvalidNoBodyFraming);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::{LinkLocalHttpEndpoint, transfer_tests::*};
    use cloud_sdk::transport::{EndpointPolicy, StreamFraming};
    use std::{format, time::Duration};

    #[test]
    fn response_coding_names_are_case_insensitive_single_tokens() {
        let mut fields = http::HeaderMap::new();
        fields.insert(CONTENT_ENCODING, HeaderValue::from_static("IDENTITY"));
        assert_eq!(identity_framing(&fields), Ok(None));
        fields.insert(TRANSFER_ENCODING, HeaderValue::from_static("Chunked"));
        assert_eq!(identity_framing(&fields), Ok(None));
        fields.insert(TRANSFER_ENCODING, HeaderValue::from_static("gzip, chunked"));
        assert_eq!(
            identity_framing(&fields),
            Err(RawHttpError::InvalidNoBodyFraming)
        );
        fields.remove(TRANSFER_ENCODING);
        fields.insert(CONTENT_ENCODING, HeaderValue::from_static("identity, gzip"));
        assert_eq!(
            identity_framing(&fields),
            Err(RawHttpError::InvalidResponseHeader)
        );
    }

    #[test]
    fn prepared_upload_needs_an_unambiguous_end_of_response() {
        let empty = StatusCode::new(204).unwrap_or_else(|| unreachable!());
        let mut fields = http::HeaderMap::new();
        ok(check_upload_head(empty, &fields));
        assert_eq!(
            check_upload_head(StatusCode::OK, &fields),
            Err(RawHttpError::InvalidNoBodyFraming)
        );
        fields.insert(TRANSFER_ENCODING, HeaderValue::from_static("chunked"));
        assert_eq!(
            check_upload_head(empty, &fields),
            Err(RawHttpError::InvalidNoBodyFraming)
        );
        ok(check_upload_head(StatusCode::OK, &fields));
        fields.insert(http::header::CONTENT_LENGTH, HeaderValue::from_static("0"));
        assert_eq!(
            check_upload_head(StatusCode::OK, &fields),
            Err(RawHttpError::InvalidNoBodyFraming)
        );
    }

    fn client(endpoint: HttpsEndpoint) -> RawHyperClient {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let tls =
            ok(ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions())
                .with_root_certificates(rustls::RootCertStore::empty())
                .with_no_client_auth();
        let agent = ok(UserAgent::new("transfer-test/1"));
        let timeouts = ok(RequestTimeouts::new(
            Duration::from_secs(2),
            Duration::from_secs(1),
        ));
        ok(RawHyperClient::new(endpoint, &agent, timeouts, tls, true))
    }

    #[test]
    fn even_an_exact_link_local_identity_cannot_authorize_credentials() {
        let local = ok(EndpointIdentity::new(
            EndpointScheme::Http,
            "169.254.169.254",
            80,
            "/",
        ));
        let endpoint = ok(LinkLocalHttpEndpoint::new_with_policy(
            "http://169.254.169.254",
            EndpointPolicy::fixed(local),
        ));
        let client = client(endpoint.into_inner());
        assert_eq!(
            client.check_authorized_target(local),
            Err(RawHttpError::TargetRejected)
        );
        let https = ok(EndpointIdentity::new(
            EndpointScheme::Https,
            local.host(),
            80,
            "/",
        ));
        assert_eq!(
            client.check_prepared_target(https),
            Err(RawHttpError::TargetRejected)
        );
    }

    #[test]
    fn signed_query_is_preserved_without_forwarding_credentials() {
        use cloud_sdk::transport::{
            PreparedTransfer, RequestHeader, RequestHeaders, RequestTarget,
        };
        let identity = ok(EndpointIdentity::new(
            EndpointScheme::Https,
            "files.example",
            443,
            "/v1",
        ));
        let endpoint = ok(HttpsEndpoint::new_with_policy(
            "https://files.example/v1",
            EndpointPolicy::fixed(identity),
        ));
        let client = client(endpoint);
        let fields = [ok(RequestHeader::new(
            "content-type",
            "application/octet-stream",
        ))];
        let template = transfer(
            identity,
            &fields,
            "named-fixture",
            Method::Put,
            StreamFraming::Declared(4),
        );
        let query = "/object?date=1&signed=path%2Fvalue%3D";
        let request = TransportRequest::new(Method::Put, ok(RequestTarget::new(query)))
            .with_headers(ok(RequestHeaders::new(&fields)));
        let call = ok(PreparedTransfer::new(
            identity,
            request,
            TransferAuthorization::PresignedQuery,
            template.policy(),
        ));
        let wire = ok(client.prepare_transfer(call.request(), call.authorization()));
        assert!(
            wire.uri()
                .path_and_query()
                .is_some_and(|p| p.as_str() == format!("/v1{query}"))
        );
        assert!(!wire.headers().contains_key(AUTHORIZATION));
        assert!(!wire.headers().contains_key("x-auth-token"));
        assert_eq!(
            wire.headers().get(ACCEPT_ENCODING),
            Some(&HeaderValue::from_static("identity"))
        );
        assert!(wire.headers().values().all(HeaderValue::is_sensitive));
    }

    #[test]
    fn actual_https_identity_and_all_wire_header_values_are_protected() {
        let identity = ok(EndpointIdentity::new(
            EndpointScheme::Https,
            "files.example",
            443,
            "/v1",
        ));
        let endpoint = ok(HttpsEndpoint::new_with_policy(
            "https://files.example/v1",
            EndpointPolicy::fixed(identity),
        ));
        let client = client(endpoint);
        ok(client.check_prepared_target(identity));
        let http = ok(EndpointIdentity::new(
            EndpointScheme::Http,
            identity.host(),
            443,
            "/v1",
        ));
        assert_eq!(
            client.check_authorized_target(http),
            Err(RawHttpError::TargetRejected)
        );
        for value in AUTH {
            let fields = fields(value);
            let transfer = transfer(
                identity,
                &fields,
                value,
                Method::Get,
                StreamFraming::Declared(4),
            );
            let wire = ok(client.prepare_transfer(transfer.request(), transfer.authorization()));
            assert!(wire.headers().values().all(HeaderValue::is_sensitive));
            assert!(!format!("{:?}", wire.headers()).contains("fixture"));
        }
    }
}
