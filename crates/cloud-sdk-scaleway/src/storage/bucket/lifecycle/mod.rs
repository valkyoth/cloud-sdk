use super::{
    Action, DELETED, Document, Error, Intent, OK, Request, Result, Storage, Tag, Text, tags, xml,
};
use crate::wire::scalar::Timestamp;
use alloc::vec::Vec;

mod codec;
mod validate;

/// A colder transition destination. Standard is not a transition target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tier {
    /// Standard One Zone.
    OneZone,
    /// Archival storage.
    Glacier,
}

/// Exactly one time basis for the current version.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Timing {
    /// Number of whole days from creation.
    Days(u32),
    /// Absolute midnight UTC.
    Date(Timestamp),
}

/// Current object expiry or delete-marker cleanup.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Expiration {
    /// Expire a live version.
    At(Timing),
    /// Remove an expired marker with no surviving noncurrent versions.
    DeleteMarker,
}

/// Transition of the current object.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Transition {
    /// When to transition.
    pub at: Timing,
    /// Colder destination.
    pub tier: Tier,
}

/// Version age and optional retention count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Noncurrent {
    /// Number of days since this version ceased to be current.
    pub days: u32,
    /// Newer noncurrent versions to retain, if specified.
    pub keep: Option<u8>,
}

/// Transition of noncurrent versions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NoncurrentTransition {
    /// Version selection.
    pub after: Noncurrent,
    /// Colder destination.
    pub tier: Tier,
}

/// All criteria are conjunctive. The empty filter applies to every object.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct Filter {
    /// Exact key prefix, without glob expansion.
    pub prefix: Option<Text>,
    /// Up to ten distinct tag predicates.
    pub tags: Vec<Tag>,
}

/// Lifecycle rule. At least one action is mandatory, even when disabled.
#[derive(Debug, Default, Eq, PartialEq)]
pub struct LifecycleRule {
    /// Optional unique rule identifier.
    pub id: Option<Text>,
    /// Enabled or disabled. Defaults to disabled.
    pub enabled: bool,
    /// Explicit selector.
    pub filter: Filter,
    /// Current object transitions.
    pub transitions: Vec<Transition>,
    /// Current version expiry or marker cleanup.
    pub expiration: Option<Expiration>,
    /// Transitions of earlier versions.
    pub noncurrent_transitions: Vec<NoncurrentTransition>,
    /// Expire earlier versions.
    pub noncurrent_expiration: Option<Noncurrent>,
    /// Abort incomplete multipart uploads after this many days.
    pub abort_after_days: Option<u32>,
}

impl<'a> Storage<'a> {
    /// Read and validate all rules without activating any of them locally.
    pub fn get_bucket_lifecycle_configuration(self) -> Result<Request<'a, Vec<LifecycleRule>>> {
        self.plan(
            Action::GetBucketLifecycleConfiguration,
            Intent::Read,
            None,
            OK,
            xml::DOCUMENT_LIMIT,
        )?
        .finish(|_, r| codec::decode(r.body()))
    }

    /// Replace the complete lifecycle configuration. This can schedule deletion.
    pub fn put_bucket_lifecycle_configuration(
        self,
        rules: &[LifecycleRule],
    ) -> Result<Request<'a, ()>> {
        let mut data = self.plan(
            Action::PutBucketLifecycleConfiguration,
            Intent::Destroy,
            None,
            OK,
            0,
        )?;
        data.document("application/xml", codec::encode(rules)?)?;
        data.empty()
    }

    /// Remove the entire lifecycle configuration.
    pub fn delete_bucket_lifecycle(self) -> Result<Request<'a, ()>> {
        self.plan(
            Action::DeleteBucketLifecycle,
            Intent::Destroy,
            None,
            DELETED,
            0,
        )?
        .empty()
    }
}
