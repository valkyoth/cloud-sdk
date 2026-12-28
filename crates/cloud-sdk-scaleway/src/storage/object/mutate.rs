use super::*;
use crate::{
    storage::{
        bucket::{Tag, tags},
        document::Document,
    },
    wire::xml::Field,
};
use alloc::vec::Vec;
use cloud_sdk::transport::StatusCode;

/// Delete preconditions. Governance bypass additionally requires a version
/// and a matching ETag; compliance retention cannot be bypassed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Delete<'a> {
    /// Optional explicit If-Match.
    pub matching: Option<ETag<'a>>,
    /// Explicit attempt to bypass governance; requires distinct approval.
    pub bypass_governance: bool,
}

/// Successful delete. A delete marker does not imply erasure of older versions.
#[derive(Debug)]
pub struct Deleted {
    /// Service-provided marker flag, when available.
    pub marker: Option<bool>,
    /// Returned version identifier, if any.
    pub version: Option<Text>,
}

/// Restore acknowledgement, not evidence that bytes are downloadable yet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Restore {
    /// Asynchronous restore started.
    Accepted,
    /// Existing restore duration updated.
    Extended,
}

pub(in crate::storage) fn boolean(value: &str) -> Result<bool> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(Error::Response),
    }
}

impl<'a> Storage<'a> {
    /// Delete one current object or exact version without implicit bypass.
    pub fn delete_object(
        self,
        object: Object<'a>,
        options: Delete<'a>,
    ) -> Result<Request<'a, Deleted>> {
        let mut d = self.object(Action::DeleteObject, Intent::Destroy, object, DELETED, 0)?;
        if let Some(tag) = options.matching {
            d.header("if-match", tag.quoted()?.as_str())?;
        }
        if options.bypass_governance {
            if object.version.is_none() || options.matching.is_none() {
                return Err(Error::Consent);
            }
            d.intent = Intent::BypassGovernance;
            d.header("x-amz-bypass-governance-retention", "true")?;
        }
        d.retain(&["x-amz-delete-marker"])?;
        d.finish(|_, r| {
            Ok(Deleted {
                marker: header(r, "x-amz-delete-marker")?.map(boolean).transpose()?,
                version: header(r, "x-amz-version-id")?.map(Text::copy).transpose()?,
            })
        })
    }

    /// Fetch at most ten object tags.
    pub fn get_object_tagging(self, object: Object<'a>) -> Result<Request<'a, Vec<Tag>>> {
        self.object(
            Action::GetObjectTagging,
            Intent::Read,
            object,
            OK,
            64 * 1024,
        )?
        .finish(|_, r| tags::decode(r.body(), 10))
    }

    /// Replace all tags on one object/version.
    pub fn put_object_tagging(self, object: Object<'a>, values: &[Tag]) -> Result<Request<'a, ()>> {
        let mut d = self.object(Action::PutObjectTagging, Intent::Write, object, OK, 0)?;
        d.document("application/xml", tags::encode(values, 10)?)?;
        d.empty()
    }

    /// Remove all tags, not the object.
    pub fn delete_object_tagging(self, object: Object<'a>) -> Result<Request<'a, ()>> {
        self.object(
            Action::DeleteObjectTagging,
            Intent::Destroy,
            object,
            DELETED,
            0,
        )?
        .empty()
    }

    /// Request a temporary restore for a positive number of days.
    pub fn restore_object(self, object: Object<'a>, days: u32) -> Result<Request<'a, Restore>> {
        if days == 0 || i32::try_from(days).is_err() {
            return Err(Error::Input);
        }
        let mut d = self.object(
            Action::RestoreObject,
            Intent::Write,
            object,
            &[StatusCode::ACCEPTED, StatusCode::OK],
            0,
        )?;
        let mut doc = Document::new("RestoreRequest")?;
        doc.number("Days", days)?;
        d.document(
            "application/xml",
            doc.finish(Field::record("RestoreRequest", &[Field::text("Days")]))?,
        )?;
        d.finish(|_, r| {
            Ok(if r.status() == StatusCode::ACCEPTED {
                Restore::Accepted
            } else {
                Restore::Extended
            })
        })
    }
}
