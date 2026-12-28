use super::*;
use crate::{
    endpoint::{BoundTarget, Destination, ReturnedUrl, S3Address},
    identity::{BucketName, ProjectId, Region, ResourceId},
    progress::{CursorKind, CursorRequest},
};
use cloud_sdk::transport::{RequestQuery, RequestTarget};

spelling!(BatchEndpoint,"A supported batch processor.", Chat=>"/v1/chat/completions",
    Responses=>"/v1/responses",Embeddings=>"/v1/embeddings",Transcriptions=>"/v1/audio/transcriptions");
spelling!(CompletionWindow,"Supported batch completion window.", Day=>"24h");
spelling!(ExpirationAnchor,"Supported result expiration reference.", CreatedAt=>"created_at");

/// Reviewed lifetime for outputs. Seconds are decimal **strings** on the wire.
#[derive(Clone, Copy)]
pub struct Expiration {
    /// Reference event.
    pub anchor: ExpirationAnchor,
    /// From one hour through one year.
    pub seconds: u32,
}

/// An official S3 virtual-hosted URL compared with an independent project,
/// region, bucket and object path. Presigned query strings are not accepted.
#[derive(Clone, Copy)]
pub struct StorageFile<'a> {
    bound: BoundTarget<'a>,
    url: &'a str,
}
impl<'a> StorageFile<'a> {
    /// Compare the URL to the exact expected object. No bucket or object is created.
    pub fn new(
        project: ProjectId<'a>,
        region: Region,
        bucket: BucketName<'a>,
        object: RequestTarget<'a>,
        url: &'a str,
        host: &'a mut [u8],
    ) -> Result<Self, Error> {
        if object.query() != RequestQuery::Absent
            || !object.as_str().ends_with(".jsonl")
            || object.as_str().ends_with("/.jsonl")
        {
            return Err(Error::Input);
        }
        let dst = Destination::s3(project, region, S3Address::VirtualHosted(bucket), host)
            .map_err(|_| Error::Binding)?;
        let bound = dst.bind(object).map_err(|_| Error::Binding)?;
        ReturnedUrl::new(url)
            .and_then(|value| value.verify_target(bound))
            .map_err(|_| Error::Binding)?;
        Ok(Self { bound, url })
    }
    /// Exact independent object identity for a separate signed operation.
    #[must_use]
    pub const fn target(self) -> BoundTarget<'a> {
        self.bound
    }
    /// Compare an untrusted, protected reference. Never use it to choose authority.
    pub fn verify(&self, remote: &crate::generative::Text) -> Result<(), Error> {
        remote
            .inspect(|url| ReturnedUrl::new(url).and_then(|url| url.verify_target(self.bound)))
            .map_err(|_| Error::Binding)
    }
    /// Compare a result against an independently selected, distinct object
    /// in this input file's project, bucket and directory. Do not construct a
    /// new destination from the returned reference.
    pub fn verify_result(
        &self,
        expected: Self,
        remote: &crate::generative::Text,
    ) -> Result<BoundTarget<'a>, Error> {
        let a = self.bound.destination();
        let b = expected.bound.destination();
        let input = self.bound.target().as_str();
        let result = expected.bound.target().as_str();
        if a.identity() != b.identity()
            || a.account() != b.account()
            || input == result
            || input.rsplit_once('/').map(|p| p.0) != result.rsplit_once('/').map(|p| p.0)
        {
            return Err(Error::Binding);
        }
        expected.verify(remote)?;
        Ok(expected.bound)
    }
}

/// Asynchronous job creation. The input file must already exist.
#[derive(Clone, Copy)]
pub struct CreateBatch<'a> {
    /// Existing Object Storage input.
    pub input_file_id: StorageFile<'a>,
    /// Processor for every row in the referenced JSONL file.
    pub endpoint: BatchEndpoint,
    /// Explicit supported window.
    pub completion_window: CompletionWindow,
    /// Optional expiration for generated files.
    pub output_expires_after: Option<Expiration>,
}

impl CreateBatch<'_> {
    pub(in crate::generative) fn encode(
        &self,
        w: &mut Writer<'_>,
        project: ProjectId<'_>,
    ) -> Result<(), Error> {
        if self.input_file_id.bound.destination().account().project() != Some(project) {
            return Err(Error::Binding);
        }
        object(w, |o| {
            o.put("completion_window", self.completion_window)?;
            o.put("endpoint", self.endpoint)?;
            o.put("input_file_id", self.input_file_id.url)?;
            if let Some(expires) = self.output_expires_after {
                if !(3600..=31_536_000).contains(&expires.seconds) {
                    return Err(Error::Input);
                }
                o.nested("output_expires_after", |v| {
                    v.put("anchor", expires.anchor)?;
                    v.value("seconds", |w| {
                        w.byte(b'"')?;
                        w.u64(u64::from(expires.seconds))?;
                        w.byte(b'"')
                    })
                })?;
            }
            Ok(())
        })
    }
}

/// Exact after/limit query. No response URL can become a continuation.
#[derive(Clone, Copy, Default)]
pub struct ListBatch<'a> {
    /// Last checked batch ID of the preceding page.
    pub after: Option<ResourceId<'a>>,
    /// Optional service limit, at most 100. Use nonzero values for a C12 traversal.
    pub limit: Option<u8>,
}
impl<'a> ListBatch<'a> {
    /// Obtain one request from a C12 After cursor; keep the cursor reservation
    /// alive until accepting the checked page. Caller clears the UUID scratch.
    pub fn from_cursor(
        cursor: &CursorRequest<'_, '_, '_>,
        id: &'a mut [u8; 36],
    ) -> Result<Self, Error> {
        if cursor.kind() != CursorKind::After || cursor.size() > 100 {
            return Err(Error::Input);
        }
        let after = cursor.with_cursor(|current| match current {
            None => Ok(None),
            Some(bytes) => {
                if bytes.len() != id.len() {
                    return Err(Error::Input);
                }
                id.copy_from_slice(bytes);
                let text = core::str::from_utf8(id).map_err(|_| Error::Input)?;
                ResourceId::new(text).map(Some).map_err(|_| Error::Input)
            }
        })?;
        Ok(Self {
            after,
            limit: Some(u8::try_from(cursor.size()).map_err(|_| Error::Input)?),
        })
    }
    pub(in crate::generative) fn query(self, w: &mut Writer<'_>) -> Result<(), Error> {
        if self.after.is_some() || self.limit.is_some() {
            w.byte(b'?')?;
        }
        let mut first = true;
        if let Some(after) = self.after {
            w.query_pair(&mut first, "after", after.as_str())?;
        }
        if let Some(n) = self.limit {
            if n > 100 {
                return Err(Error::Input);
            }
            w.query_u64(&mut first, "limit", u64::from(n))?;
        }
        Ok(())
    }
}
