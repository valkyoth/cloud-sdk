use super::{
    Action, DELETED, Document, Error, Intent, OK, Request, Result, Storage, Text,
    xml::{self, opt},
};
use crate::wire::xml::{Field, Occurs};
use alloc::vec::Vec;
use cloud_sdk::transport::{EndpointIdentity, EndpointScheme, HeaderName};

/// Object methods a CORS rule can grant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CorsMethod {
    /// Download.
    Get,
    /// Metadata retrieval.
    Head,
    /// Upload.
    Put,
    /// Form submission.
    Post,
    /// Deletion.
    Delete,
}

impl CorsMethod {
    pub(in crate::storage) fn token(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Put => "PUT",
            Self::Post => "POST",
            Self::Delete => "DELETE",
        }
    }

    fn parse(node: xml::Node<'_, '_>) -> Result<Self> {
        match xml::value(node)?.as_str() {
            "GET" => Ok(Self::Get),
            "HEAD" => Ok(Self::Head),
            "PUT" => Ok(Self::Put),
            "POST" => Ok(Self::Post),
            "DELETE" => Ok(Self::Delete),
            _ => Err(Error::Response),
        }
    }
}

/// One ordered rule. Wildcards are never inserted on behalf of the caller.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct CorsRule {
    /// Unique optional identifier.
    pub id: Option<Text>,
    /// Exact origins, wildcard subdomains or explicit "*".
    pub origins: Vec<Text>,
    /// Methods, in evaluation order.
    pub methods: Vec<CorsMethod>,
    /// Allowed request header names or single-wildcard patterns.
    pub allowed_headers: Vec<Text>,
    /// Response header names exposed to the client.
    pub expose_headers: Vec<Text>,
    /// Optional preflight cache duration.
    pub max_age_seconds: Option<u32>,
}

const CONFIG: Field<'_> = Field::record(
    "CORSConfiguration",
    &[Field::record(
        "CORSRule",
        &[
            opt("ID"),
            Field::text("AllowedOrigin").occurs(Occurs::OneOrMore),
            Field::text("AllowedMethod").occurs(Occurs::OneOrMore),
            Field::text("AllowedHeader").occurs(Occurs::Repeated),
            Field::text("ExposeHeader").occurs(Occurs::Repeated),
            opt("MaxAgeSeconds"),
        ],
    )
    .occurs(Occurs::OneOrMore)],
);

pub(in crate::storage) fn origin(value: &str, pattern: bool) -> Result<()> {
    if pattern && value == "*" {
        return Ok(());
    }
    let (scheme, rest) = value.split_once("://").ok_or(Error::Input)?;
    let (scheme, default) = match scheme {
        "http" => (EndpointScheme::Http, 80),
        "https" => (EndpointScheme::Https, 443),
        _ => return Err(Error::Input),
    };
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) if port.bytes().all(|b| b.is_ascii_digit()) => {
            (host, port.parse().map_err(|_| Error::Input)?)
        }
        _ => (rest, default),
    };
    let host = if pattern {
        host.strip_prefix("*.").unwrap_or(host)
    } else {
        host
    };
    EndpointIdentity::new(scheme, host, port, "/").map_err(|_| Error::Input)?;
    Ok(())
}

fn validate(rules: &[CorsRule]) -> Result<()> {
    if !(1..=100).contains(&rules.len()) {
        return Err(Error::Limit);
    }
    for (i, r) in rules.iter().enumerate() {
        if let Some(id) = &r.id {
            super::super::text::bounded(id.as_str(), 255)?;
            if rules.iter().take(i).any(|p| p.id == r.id) {
                return Err(Error::Input);
            }
        }
        if r.origins.is_empty()
            || r.methods.is_empty()
            || r.methods.len() > 5
            || r.max_age_seconds
                .is_some_and(|s| s > i32::MAX.unsigned_abs())
        {
            return Err(Error::Input);
        }
        for (i, m) in r.methods.iter().enumerate() {
            if r.methods.iter().take(i).any(|p| p == m) {
                return Err(Error::Input);
            }
        }
        for values in [&r.origins, &r.allowed_headers, &r.expose_headers] {
            if values.len() > 100 {
                return Err(Error::Limit);
            }
            for (i, v) in values.iter().enumerate() {
                if values
                    .iter()
                    .take(i)
                    .any(|p| p.as_str().eq_ignore_ascii_case(v.as_str()))
                {
                    return Err(Error::Input);
                }
            }
        }
        for v in &r.origins {
            origin(v.as_str(), true)?;
        }
        for name in &r.allowed_headers {
            let name = name.as_str();
            if name.matches('*').count() > 1 {
                return Err(Error::Input);
            }
            HeaderName::new(name).map_err(|_| Error::Input)?;
        }
        for name in &r.expose_headers {
            if name.as_str().contains('*') {
                return Err(Error::Input);
            }
            HeaderName::new(name.as_str()).map_err(|_| Error::Input)?;
        }
    }
    Ok(())
}

fn encode(rules: &[CorsRule]) -> Result<Text> {
    validate(rules)?;
    let mut doc = Document::new("CORSConfiguration")?;
    for r in rules {
        doc.start("CORSRule")?;
        if let Some(id) = &r.id {
            doc.leaf("ID", id.as_str())?;
        }
        for v in &r.origins {
            doc.leaf("AllowedOrigin", v.as_str())?;
        }
        for m in &r.methods {
            doc.leaf("AllowedMethod", m.token())?;
        }
        for v in &r.allowed_headers {
            doc.leaf("AllowedHeader", v.as_str())?;
        }
        for v in &r.expose_headers {
            doc.leaf("ExposeHeader", v.as_str())?;
        }
        if let Some(s) = r.max_age_seconds {
            doc.number("MaxAgeSeconds", s)?;
        }
        doc.end()?;
    }
    let result = doc.finish(CONFIG)?;
    if result.as_str().len() > 64 * 1024 {
        return Err(Error::Limit);
    }
    Ok(result)
}

impl<'a> Storage<'a> {
    /// Read all configured rules, rejecting unknown methods or duplicate IDs.
    pub fn get_bucket_cors(self) -> Result<Request<'a, Vec<CorsRule>>> {
        self.plan(Action::GetBucketCors, Intent::Read, None, OK, 64 * 1024)?
            .finish(|_, r| {
                xml::document(r.body(), CONFIG, |root| {
                    let rules = xml::many(root, "CORSRule", 100, |n| {
                        Ok(CorsRule {
                            id: xml::optional(n, "ID")?,
                            origins: xml::many(n, "AllowedOrigin", 100, xml::value)?,
                            methods: xml::many(n, "AllowedMethod", 5, CorsMethod::parse)?,
                            allowed_headers: xml::many(n, "AllowedHeader", 100, xml::value)?,
                            expose_headers: xml::many(n, "ExposeHeader", 100, xml::value)?,
                            max_age_seconds: n
                                .single("MaxAgeSeconds")?
                                .map(xml::number)
                                .transpose()?,
                        })
                    })?;
                    validate(&rules).map_err(|_| Error::Response)?;
                    Ok(rules)
                })
            })
    }

    /// Replace all CORS rules, including the origin and method allowlists.
    pub fn put_bucket_cors(self, rules: &[CorsRule]) -> Result<Request<'a, ()>> {
        let mut data = self.plan(Action::PutBucketCors, Intent::Security, None, OK, 0)?;
        data.document("application/xml", encode(rules)?)?;
        data.empty()
    }

    /// Remove all cross-origin rules.
    pub fn delete_bucket_cors(self) -> Result<Request<'a, ()>> {
        self.plan(Action::DeleteBucketCors, Intent::Security, None, DELETED, 0)?
            .empty()
    }
}
