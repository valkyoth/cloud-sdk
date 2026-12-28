use cloud_sdk::{
    Method,
    authentication::{AuthenticationScope, ScopeRequirement::Required, SigningKeyId, UnixTime},
    operation::PreparedRequest,
    transport::{EndpointIdentity, EndpointPolicy, EndpointScheme, RequestQuery, TransportRequest},
};
use core::fmt;

use super::SigningError;

/// Borrowed snapshot from one protected credential generation.
///
/// Pass the actual scope of the product-issued key, not a scope copied from
/// the request. Source bytes remain caller-owned (for example, borrow inside
/// a `SecretBoxBytes::with_secret` callback). They do not enter the output.
pub struct SigningCredentials<'a> {
    scope: AuthenticationScope<'a>,
    pub(super) access: SigningKeyId<'a>,
    pub(super) secret: &'a [u8],
    pub(super) expires: Option<UnixTime>,
}

impl<'a> SigningCredentials<'a> {
    /// Borrows a bounded access/secret key pair and optional exclusive UTC deadline.
    pub fn new(
        scope: AuthenticationScope<'a>,
        access: &'a str,
        secret: &'a [u8],
        expires: Option<UnixTime>,
    ) -> Result<Self, SigningError> {
        let access = SigningKeyId::new(access).map_err(|_| SigningError::Credential)?;
        if !access
            .as_str()
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || !(1..=MAX_SECRET_BYTES).contains(&secret.len())
            || !secret.iter().all(u8::is_ascii_graphic)
        {
            return Err(SigningError::Credential);
        }
        Ok(Self {
            scope,
            access,
            secret,
            expires,
        })
    }
}

impl fmt::Debug for SigningCredentials<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SigningCredentials([redacted])")
    }
}

pub(super) const MAX_SECRET_BYTES: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Service {
    S3,
    Sqs,
    Sns,
}

impl Service {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::S3 => "s3",
            Self::Sqs => "sqs",
            Self::Sns => "sns",
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Binding<'a> {
    pub(super) endpoint: EndpointIdentity<'a>,
    pub(super) service: Service,
    pub(super) region: &'static str,
}

impl<'a> Binding<'a> {
    pub(super) fn validate(
        prepared: PreparedRequest<'a>,
        credentials: &SigningCredentials<'_>,
    ) -> Result<Self, SigningError> {
        let provider = prepared.service();
        let policy = prepared.authentication_policy();
        let Required(endpoint) = policy.endpoint_requirement() else {
            return Err(SigningError::Scope);
        };
        if provider.provider_id().as_str() != "scaleway"
            || policy.provider_requirement() != Required(provider.provider_id())
            || policy.service_requirement() != Required(provider.service_id())
            || endpoint.scheme() != EndpointScheme::Https
            || endpoint.effective_port() != 443
            || endpoint.base_path() != "/"
        {
            return Err(SigningError::Scope);
        }
        policy
            .validate(credentials.scope)
            .map_err(|_| SigningError::Scope)?;
        let (service, region) = authority(endpoint.host())?;
        if provider.service_id().as_str() != service.name() {
            return Err(SigningError::Scope);
        }
        match provider.endpoint_policy() {
            EndpointPolicy::Fixed(identity) if identity == endpoint => {}
            EndpointPolicy::RegionDerived(origin)
                if origin.identity() == endpoint && origin.region() == region => {}
            _ => return Err(SigningError::Scope),
        }
        let request = prepared.transport_request();
        let method = request.method();
        if prepared.operation_id().is_none()
            || !matches!(
                method,
                Method::Get | Method::Head | Method::Post | Method::Put | Method::Delete
            )
            || (service != Service::S3 && !matches!(method, Method::Get | Method::Post))
            || (matches!(method, Method::Get | Method::Head | Method::Delete)
                && !request.body().is_empty())
        {
            return Err(SigningError::Operation);
        }
        Ok(Self {
            endpoint,
            service,
            region,
        })
    }

    pub(super) fn require_object(self, request: TransportRequest<'_>) -> Result<(), SigningError> {
        let path = request
            .target()
            .path()
            .as_str()
            .strip_prefix('/')
            .ok_or(SigningError::Operation)?;
        let key = if self.endpoint.host().starts_with("s3.") {
            path.split_once('/').map_or("", |(_, key)| key)
        } else {
            path
        };
        if self.service != Service::S3 || key.is_empty() {
            return Err(SigningError::Unsupported);
        }
        // A checksum-bound PUT is not a bucket policy, copy, or ACL grant.
        // Only the two multipart selectors are valid for an upload here.
        if request.method() == Method::Put {
            if request.headers().get("x-amz-copy-source").is_some() {
                return Err(SigningError::Unsupported);
            }
            if let RequestQuery::Canonical(query) = request.target().query() {
                let mut part = false;
                let mut upload = false;
                for pair in query.pairs() {
                    if pair.value().is_none_or(str::is_empty) {
                        return Err(SigningError::Unsupported);
                    }
                    match pair.key() {
                        "partNumber" if !part => part = true,
                        "uploadId" if !upload => upload = true,
                        _ => return Err(SigningError::Unsupported),
                    }
                }
                if part != upload {
                    return Err(SigningError::Unsupported);
                }
            }
        }
        Ok(())
    }
}

fn authority(host: &str) -> Result<(Service, &'static str), SigningError> {
    for (name, region) in [
        ("s3.fr-par.scw.cloud", "fr-par"),
        ("s3.nl-ams.scw.cloud", "nl-ams"),
        ("s3.pl-waw.scw.cloud", "pl-waw"),
        ("s3.it-mil.scw.cloud", "it-mil"),
    ] {
        if host == name {
            return Ok((Service::S3, region));
        }
        if let Some(bucket) = host
            .strip_suffix(name)
            .and_then(|prefix| prefix.strip_suffix('.'))
            && bucket.len() >= 3
            && !bucket.contains('.')
            && !bucket.starts_with("xn--")
        {
            return Ok((Service::S3, region));
        }
    }
    match host {
        "sqs.mnq.fr-par.scaleway.com" => Ok((Service::Sqs, "fr-par")),
        "sqs.mnq.nl-ams.scaleway.com" => Ok((Service::Sqs, "nl-ams")),
        "sns.mnq.fr-par.scaleway.com" => Ok((Service::Sns, "fr-par")),
        "sns.mnq.nl-ams.scaleway.com" => Ok((Service::Sns, "nl-ams")),
        _ => Err(SigningError::Scope),
    }
}
