use cloud_sdk::transport::{MAX_HEADER_VALUE_BYTES, TransportRequest};
use core::fmt::Write;

use super::{
    SigningError,
    binding::{Binding, Service},
    clock::Window,
    crypto::{self, SigningKey},
    headers::Headers,
    query,
    text::Text,
};

// Includes the worst-case tripled path, query expansion, headers and signed names.
const MAX_CANONICAL: usize = 49_152;

pub(super) struct Chain {
    pub(super) key: SigningKey,
    pub(super) scope: Text,
    pub(super) previous: Text,
}

pub(super) struct Input<'a> {
    pub(super) domain: Binding<'a>,
    pub(super) request: TransportRequest<'a>,
    pub(super) window: &'a Window,
    pub(super) access: &'a str,
}

impl Input<'_> {
    pub(super) fn sign(
        &self,
        secret: &[u8],
        headers: &mut Headers<'_>,
        payload: &str,
        presign: Option<u32>,
    ) -> Result<(Chain, Option<Text>), SigningError> {
        let date = self.window.date()?;
        let timestamp = self.window.timestamp();
        let region = self.domain.region;
        let service = self.domain.service.name();
        let mut scope = Text::new(64)?;
        write!(scope, "{date}/{region}/{service}/aws4_request")?;
        let names = headers.signed_names()?;
        let extra = presign
            .map(|ttl| {
                query::parameters(self.access, scope.as_str(), timestamp, ttl, names.as_str())
            })
            .transpose()?;
        let canonical = self.render(headers, names.as_str(), payload, extra.as_ref())?;
        let hash = crypto::sha256(canonical.as_str().as_bytes())?;
        drop(canonical);
        let mut to_sign = Text::new(192)?;
        write!(
            to_sign,
            "AWS4-HMAC-SHA256\n{timestamp}\n{}\n{}",
            scope.as_str(),
            hash.as_str()
        )?;
        let key = SigningKey::derive(secret, date, region, service)?;
        let previous = key.sign(to_sign.as_str())?;
        let target = if let Some(extra) = extra {
            Some(query::target(
                self.request.target(),
                &extra,
                previous.as_str(),
            )?)
        } else {
            let mut auth = Text::new(MAX_HEADER_VALUE_BYTES)?;
            write!(
                auth,
                "AWS4-HMAC-SHA256 Credential={}/{}, SignedHeaders={}, Signature={}",
                self.access,
                scope.as_str(),
                names.as_str(),
                previous.as_str()
            )?;
            headers.generate("authorization", auth)?;
            None
        };
        Ok((
            Chain {
                key,
                scope,
                previous,
            },
            target,
        ))
    }

    pub(super) fn render(
        &self,
        headers: &Headers<'_>,
        names: &str,
        payload: &str,
        extra: Option<&Text>,
    ) -> Result<Text, SigningError> {
        let target = self.request.target();
        // URI bytes expand at most threefold, including added '=' for flags.
        // Reserve once for this request, not the global maximum on every call.
        let bound = target
            .len()
            .saturating_mul(3)
            .saturating_add(headers.encoded_len())
            .saturating_add(names.len())
            .saturating_add(extra.map_or(0, |q| q.as_str().len()))
            .saturating_add(128);
        let mut out = Text::new(bound.min(MAX_CANONICAL))?;
        writeln!(out, "{}", self.request.method().as_str())?;
        let path = target.path().as_str();
        if self.domain.service == Service::S3 {
            // S3 does not normalize or double escape. The prepared target
            // must already have the S3 wire spelling for every object byte.
            if !path.bytes().all(|b| {
                b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~' | b'%')
            }) {
                return Err(SigningError::Operation);
            }
            out.write_str(path)?;
        } else {
            out.encode(path.as_bytes(), true)?;
        }
        out.write_char('\n')?;
        query::canonical(target.query(), extra, &mut out)?;
        out.write_char('\n')?;
        headers.canonical(&mut out)?;
        write!(out, "\n{names}\n{payload}")?;
        Ok(out)
    }
}
