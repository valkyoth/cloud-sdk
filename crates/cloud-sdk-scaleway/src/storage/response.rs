use super::{Action, Error, Request, Result, Text, text::reserve, xml};
use alloc::vec::Vec;
use cloud_sdk::{
    operation::CheckedResponseGuard,
    transport::{
        RawResponsePolicy, ResponseBuffer, ResponseContentType, ResponseHeaders,
        ResponseMediaPolicy, StatusCode,
    },
};

// Keep borrowed bytes inside either the raw response buffer or C10's checked
// response guard. No intermediate copy of user metadata or object bodies.
pub(super) struct Response<'a> {
    status: StatusCode,
    body: &'a [u8],
    headers: &'a ResponseHeaders<'a>,
}

impl<'a> Response<'a> {
    pub fn status(&self) -> StatusCode {
        self.status
    }
    pub fn body(&self) -> &'a [u8] {
        self.body
    }
}

/// Fully validated result. Header names are allowlisted per operation.
#[derive(Debug)]
pub struct Reply<T> {
    /// Final status, never informational, redirected or inferred.
    pub status: StatusCode,
    /// Operation-specific result.
    pub value: T,
    headers: Vec<(Text, Text)>,
}

impl<T> Reply<T> {
    /// Read a retained header. Treat values as sensitive.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.as_str().eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

pub(super) fn header<'a>(response: &Response<'a>, name: &str) -> Result<Option<&'a str>> {
    response
        .headers
        .get(name)
        .map(|entry| core::str::from_utf8(entry.value()).map_err(|_| Error::Response))
        .transpose()
}

impl<T> Request<'_, T> {
    pub(super) fn finish(
        &self,
        policy: RawResponsePolicy<'_>,
        buffer: &ResponseBuffer<'_>,
    ) -> Result<Reply<T>> {
        buffer
            .with_response(|r| {
                self.receive(
                    policy,
                    &Response {
                        status: r.status(),
                        body: r.body(),
                        headers: r.headers(),
                    },
                )
            })
            .map_err(|_| Error::DeliveryUnknown)?
    }

    pub(super) fn finish_checked(
        &self,
        policy: RawResponsePolicy<'_>,
        checked: CheckedResponseGuard<'_>,
    ) -> Result<Reply<T>> {
        checked.decode_owned(|r| {
            self.receive(
                policy,
                &Response {
                    status: r.status(),
                    body: r.body(),
                    headers: r.headers(),
                },
            )
        })
    }

    fn receive(&self, policy: RawResponsePolicy<'_>, r: &Response<'_>) -> Result<Reply<T>> {
        let status = r.status();
        let body = r.body();
        if body.len() > policy.body_limit(status) {
            return Err(Error::Limit);
        }
        let mut headers: Vec<(Text, Text)> = reserve(r.headers.len())?;
        for entry in r.headers.iter() {
            if !policy.admits_header(entry.name())
                || headers
                    .iter()
                    .any(|(k, _)| k.as_str().eq_ignore_ascii_case(entry.name()))
            {
                return Err(Error::Response);
            }
            headers.push((
                Text::copy(entry.name())?,
                Text::copy(core::str::from_utf8(entry.value()).map_err(|_| Error::Response)?)?,
            ));
        }
        if let Some(region) = header(r, "x-amz-bucket-region")?
            && region != self.data.client.region.as_str()
        {
            return Err(Error::Scope);
        }
        let content = header(r, "content-type")?
            .map(ResponseContentType::new)
            .transpose()
            .map_err(|_| Error::Response)?;
        match (policy.media_policy(status), content) {
            (
                ResponseMediaPolicy::Optional(media) | ResponseMediaPolicy::Required(media),
                Some(kind),
            ) if media.iter().any(|m| kind.matches(*m)) => {}
            (ResponseMediaPolicy::Optional(_) | ResponseMediaPolicy::Forbidden, None)
                if body.is_empty() => {}
            _ => return Err(Error::Response),
        }
        if self.action().method() == cloud_sdk::Method::Head && !body.is_empty() {
            return Err(Error::Response);
        }
        if !status.is_success() {
            return Err(
                xml::failure(status.get(), body).or_else(|_| xml::failure(status.get(), &[]))?
            );
        }
        if !self.data.rules.statuses.contains(&status) {
            return Err(Error::Response);
        }
        let version = header(r, "x-amz-version-id")?;
        if self.header("x-amz-server-side-encryption").is_some() {
            for name in [
                "x-amz-server-side-encryption",
                "x-amz-server-side-encryption-aws-kms-key-id",
                "x-amz-server-side-encryption-bucket-key-enabled",
            ] {
                let expected = self.header(name);
                let actual = header(r, name)?;
                if expected != actual && !(expected == Some("false") && actual.is_none()) {
                    return Err(Error::Integrity);
                }
            }
        }
        let legacy = header(r, "versionid")?;
        if legacy.is_some() && version.is_some() {
            return Err(Error::Response);
        }
        if let Some(value) = version.or(legacy) {
            super::object::Version::new(value).map_err(|_| Error::Response)?;
            if self.data.version.is_some_and(|v| v.as_str() != value) {
                return Err(Error::Scope);
            }
        } else if self.data.version.is_some()
            && matches!(self.action(), Action::GetObject | Action::HeadObject)
        {
            return Err(Error::Scope);
        }
        if matches!(
            self.action(),
            Action::CopyObject | Action::UploadPartCopy | Action::CompleteMultipartUpload
        ) && !body.is_empty()
            && let Ok(failure) = xml::failure(status.get(), body)
        {
            return Err(failure);
        }
        let value = (self.decode)(&self.data, r)?;
        Ok(Reply {
            status,
            value,
            headers,
        })
    }
}
