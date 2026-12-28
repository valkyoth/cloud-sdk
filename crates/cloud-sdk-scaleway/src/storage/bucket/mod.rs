//! Bucket discovery, creation, deletion and whole-configuration replacement.
//! Updates never merge with remote state or enable unrelated AWS extensions.

pub(super) mod cors;
pub(super) mod discover;
mod lifecycle;
pub(super) mod tags;

pub use cors::{CorsMethod, CorsRule};
pub use discover::{Bucket, BucketPage, ListBuckets, Owner};
pub use lifecycle::{
    Expiration, Filter, LifecycleRule, Noncurrent, NoncurrentTransition, Tier, Timing, Transition,
};
pub use tags::Tag;

use super::{
    Action, Error, Intent, Request, Result, Storage, Text,
    build::{DELETED, OK},
    document::Document,
    text::Build,
    xml::{self, opt},
};
use crate::wire::xml::Field;
use core::fmt::Write;

/// Versioning can be enabled or suspended, never reset to an unversioned state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Versioning {
    /// Preserve new versions.
    Enabled,
    /// Suspend new versioning; existing versions are not removed.
    Suspended,
}

/// Create-time settings. No public ACL, implicit owner switch or custom URL.
#[derive(Clone, Copy, Debug, Default)]
pub struct CreateBucket {
    /// Emit the client's location constraint instead of the default empty body.
    pub location_constraint: bool,
    /// Enable object lock at creation, requiring irreversible intent.
    pub object_lock: bool,
}

const VERSIONING: Field<'_> = Field::record("VersioningConfiguration", &[opt("Status")]);

impl<'a> Storage<'a> {
    /// Create a private bucket in the independently selected region.
    pub fn create_bucket(self, settings: CreateBucket) -> Result<Request<'a, ()>> {
        let intent = if settings.object_lock {
            Intent::Irreversible
        } else {
            Intent::Write
        };
        let mut data = self.plan(Action::CreateBucket, intent, None, OK, 0)?;
        if settings.location_constraint {
            let mut xml = Document::new("CreateBucketConfiguration")?;
            xml.leaf("LocationConstraint", self.region.as_str())?;
            data.document(
                "application/xml",
                xml.finish(Field::record(
                    "CreateBucketConfiguration",
                    &[Field::text("LocationConstraint")],
                ))?,
            )?;
        }
        if settings.object_lock {
            data.header("x-amz-bucket-object-lock-enabled", "true")?;
        }
        data.empty()
    }

    /// Check access to a bucket. A 403 is not reported as absence.
    pub fn head_bucket(self) -> Result<Request<'a, ()>> {
        self.plan(Action::HeadBucket, Intent::Read, None, OK, 0)?
            .empty()
    }

    /// Delete only an empty bucket. No recursive deletion, retention bypass
    /// or automatic removal of versions, markers or active uploads.
    pub fn delete_bucket(self) -> Result<Request<'a, ()>> {
        self.plan(Action::DeleteBucket, Intent::Destroy, None, DELETED, 0)?
            .empty()
    }

    /// Return the confirmed region, rejecting an unexpected location.
    pub fn get_bucket_location(self) -> Result<Request<'a, crate::identity::Region>> {
        self.plan(Action::GetBucketLocation, Intent::Read, None, OK, 4096)?
            .finish(|data, r| {
                let actual =
                    xml::document(r.body(), Field::text("LocationConstraint"), xml::value)?;
                if actual.as_str() != data.client.region.as_str() {
                    return Err(Error::Scope);
                }
                Ok(data.client.region)
            })
    }

    /// Read versioning. None means a validated configuration without Status.
    pub fn get_bucket_versioning(self) -> Result<Request<'a, Option<Versioning>>> {
        self.plan(Action::GetBucketVersioning, Intent::Read, None, OK, 4096)?
            .finish(|data, r| {
                let mut bound = Build::new(192);
                let name = data.client.bucket().ok_or(Error::Scope)?.as_str();
                write!(
                    bound,
                    "http://s3.{}.scw.cloud/{name}/doc/2006-03-01/",
                    data.client.region.as_str()
                )?;
                xml::document_ns(r.body(), VERSIONING, Some(bound.0.as_str()), |root| {
                    match xml::optional(root, "Status")?.as_ref().map(Text::as_str) {
                        None => Ok(None),
                        Some("Enabled") => Ok(Some(Versioning::Enabled)),
                        Some("Suspended") => Ok(Some(Versioning::Suspended)),
                        _ => Err(Error::Response),
                    }
                })
            })
    }

    /// Replace the versioning state. Enabling cannot be fully undone;
    /// suspending changes overwrite behavior and requires destructive consent.
    pub fn put_bucket_versioning(self, state: Versioning) -> Result<Request<'a, ()>> {
        let (status, intent) = match state {
            Versioning::Suspended if self.locked => return Err(Error::Consent),
            Versioning::Enabled => ("Enabled", Intent::Irreversible),
            Versioning::Suspended => ("Suspended", Intent::Destroy),
        };
        let mut data = self.plan(Action::PutBucketVersioning, intent, None, OK, 0)?;
        let mut doc = Document::new("VersioningConfiguration")?;
        doc.leaf("Status", status)?;
        data.document("application/xml", doc.finish(VERSIONING)?)?;
        data.empty()
    }
}
