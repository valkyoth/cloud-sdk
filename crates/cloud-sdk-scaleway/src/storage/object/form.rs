use super::*;
use crate::{
    storage::{
        Bytes,
        bucket::{CorsMethod, cors},
        digest::content_md5,
    },
    wire::multipart::{Limits, Multipart, Part},
};
use cloud_sdk::transport::{HeaderName, MediaType, StatusCode};

/// CORS evaluation of one specific request. No credentials are transmitted.
#[derive(Clone, Copy)]
pub struct Preflight<'a> {
    /// Browser origin, without a path.
    pub origin: &'a str,
    /// Proposed request method.
    pub method: CorsMethod,
    /// Proposed request header names, not values.
    pub headers: &'a [&'a str],
}

/// A matching allow-origin, method and requested-header set.
#[derive(Debug)]
pub struct PreflightResult {
    /// Whether the service returned a wildcard instead of the exact origin.
    pub wildcard: bool,
    /// Maximum cache duration in seconds.
    pub max_age_seconds: Option<u32>,
}

/// Bounded HTML form upload. No extra fields, policy passthrough or redirects.
#[derive(Clone, Copy)]
pub struct Form<'a> {
    /// File payload, never interpreted as UTF-8.
    pub file: &'a [u8],
    /// File media-type essence.
    pub media: &'a str,
    /// Caller-selected collision-checked MIME boundary.
    pub boundary: &'a str,
}

impl<'a> Storage<'a> {
    /// Perform an unsigned CORS preflight. A matching HTTP status alone is not a grant.
    pub fn options_object(
        self,
        key: ObjectKey<'a>,
        spec: Preflight<'a>,
    ) -> Result<Request<'a, PreflightResult>> {
        cors::origin(spec.origin, false)?;
        if spec.headers.len() > 32 {
            return Err(Error::Limit);
        }
        let mut d = self.plan(
            Action::OptionsObject,
            Intent::Read,
            Some(key),
            &[StatusCode::OK, StatusCode::NO_CONTENT],
            0,
        )?;
        d.header("origin", spec.origin)?;
        d.header("access-control-request-method", spec.method.token())?;
        let mut names = Build::new(1024);
        for (i, name) in spec.headers.iter().enumerate() {
            HeaderName::new(name).map_err(|_| Error::Input)?;
            if name.contains('*')
                || spec
                    .headers
                    .iter()
                    .take(i)
                    .any(|p| p.eq_ignore_ascii_case(name))
            {
                return Err(Error::Input);
            }
            if i != 0 {
                names.write_char(',')?;
            }
            names.write_str(name)?;
        }
        if !spec.headers.is_empty() {
            d.header("access-control-request-headers", names.0.as_str())?;
        }
        d.retain(&[
            "access-control-allow-origin",
            "access-control-allow-methods",
            "access-control-allow-headers",
            "access-control-expose-headers",
            "access-control-max-age",
        ])?;
        d.check = Check::Preflight(spec);
        d.finish(|d, r| {
            let Check::Preflight(spec) = d.check else {
                return Err(Error::Scope);
            };
            let origin = header(r, "access-control-allow-origin")?.ok_or(Error::Response)?;
            let methods = header(r, "access-control-allow-methods")?.ok_or(Error::Response)?;
            let allowed = header(r, "access-control-allow-headers")?.unwrap_or_default();
            if !matches!(origin, "*") && origin != spec.origin
                || !methods.split(',').any(|v| v.trim() == spec.method.token())
                || !spec.headers.iter().all(|n| {
                    allowed.split(',').any(|v| {
                        v.trim().eq_ignore_ascii_case(n)
                            || v.trim() == "*" && !n.eq_ignore_ascii_case("authorization")
                    })
                })
            {
                return Err(Error::Scope);
            }
            let max_age_seconds = header(r, "access-control-max-age")?
                .map(read::decimal)
                .transpose()?
                .map(u32::try_from)
                .transpose()
                .map_err(|_| Error::Response)?;
            Ok(PreflightResult {
                wildcard: origin == "*",
                max_age_seconds,
            })
        })
    }

    /// Header-authenticated multipart form, fixed key, file last. Explicit
    /// overwrite authority is mandatory; no delegated browser credential.
    pub fn post_object(self, key: ObjectKey<'a>, form: Form<'a>) -> Result<Request<'a, Written>> {
        if key.as_str().contains("\u{24}{") {
            return Err(Error::Input);
        }
        MediaType::new(form.media).map_err(|_| Error::Input)?;
        let mut d = self.plan(
            Action::PostObject,
            Intent::Destroy,
            None,
            &[StatusCode::OK, StatusCode::NO_CONTENT],
            0,
        )?;
        let md5 = content_md5(form.file)?;
        let parts = [
            Part::text("key", key.as_str()),
            Part::text("Content-Type", form.media),
            Part::text("Content-MD5", md5.as_str()),
            Part::text("success_action_status", "200"),
            Part::file("file", "object", form.media, form.file),
        ];
        let form_body = Multipart::new(
            form.boundary,
            &parts,
            Limits {
                max_parts: 5,
                max_part_bytes: 8 * 1024 * 1024,
                max_body_bytes: 8 * 1024 * 1024,
            },
        )
        .map_err(|_| Error::Input)?;
        let mut field = [0; 100];
        d.header(
            "content-type",
            form_body.content_type(&mut field)?.as_str()?,
        )?;
        let mut scratch = Bytes::zeroed(form_body.encoded_len())?;
        let encoded = form_body.encode(&mut scratch.0)?;
        let mut bytes = Bytes::zeroed(encoded.as_bytes().len())?;
        bytes.0.copy_from_slice(encoded.as_bytes());
        d.key = Some(key);
        d.payload = form.file;
        d.binary = Some(bytes);
        d.retain(&[
            "etag",
            "x-amz-version-id",
            "x-amz-checksum-sha256",
            "x-amz-checksum-type",
        ])?;
        d.finish(write::written)
    }
}
