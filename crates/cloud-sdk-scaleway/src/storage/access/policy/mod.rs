//! Current Scaleway bucket policy language, not an unrestricted AWS policy.
//! IAM remains server-enforced. None of these permissions enables HTTP dispatch.

mod action;
mod codec;
mod condition;
mod json;

pub use action::Permission;
pub use condition::{Condition, Key, Operator};

use super::*;
use crate::identity::ResourceId;
use action::Scope;
use alloc::vec::Vec;
use cloud_sdk::transport::{MediaType, StatusCode};
use core::fmt::Write;

const LIMIT: usize = 20 * 1024;
const VERSION: &str = "2023-04-17";

/// Exact IAM subject. No inference from ambiguous bare IDs.
#[derive(Debug, Eq, PartialEq)]
pub enum Principal {
    /// IAM application UUID.
    Application(Text),
    /// IAM user UUID.
    User(Text),
}

/// A single wildcard or an explicit SCW subject list.
#[derive(Debug, Eq, PartialEq)]
pub enum Principals {
    /// Public grant; requires publishing consent even with conditions.
    Everyone,
    /// One or more canonical IAM identities.
    Scw(Vec<Principal>),
}

/// Resources are local to the already bound bucket.
#[derive(Debug, Eq, PartialEq)]
pub enum Resource {
    /// The bucket itself.
    Bucket,
    /// Every object in this bucket.
    Objects,
    /// A specific directory prefix without the trailing slash and star.
    Prefix(Text),
}

/// One Allow statement. The current policy version denies ungranted actions.
#[derive(Debug, Eq, PartialEq)]
pub struct Statement {
    /// Optional statement ID.
    pub sid: Option<Text>,
    /// Explicit subjects or everyone.
    pub principals: Principals,
    /// Permitted operations, not arbitrary names.
    pub actions: Vec<Permission>,
    /// Exact scopes local to this bucket.
    pub resources: Vec<Resource>,
    /// Conjunctive condition entries.
    pub conditions: Vec<Condition>,
}

/// Whole-policy replacement using the supported 2023-04-17 syntax.
#[derive(Debug, Eq, PartialEq)]
pub struct Policy {
    /// Optional policy identifier.
    pub id: Option<Text>,
    /// Explicit statements.
    pub statements: Vec<Statement>,
}

/// Reported public status. It does not imply a permission for the local caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PolicyStatus {
    /// Explicit service boolean.
    pub public: bool,
}

fn unique<T: Eq>(items: &[T], max: usize) -> Result<()> {
    if items.is_empty() || items.len() > max {
        return Err(Error::Input);
    }
    for (i, item) in items.iter().enumerate() {
        if items.iter().take(i).any(|p| p == item) {
            return Err(Error::Input);
        }
    }
    Ok(())
}

impl Statement {
    fn validate(&self) -> Result<bool> {
        if let Some(s) = &self.sid {
            bounded(s.as_str(), 280)?;
        }
        if let Principals::Scw(ids) = &self.principals {
            unique(ids, 100)?;
            for id in ids {
                let (Principal::Application(id) | Principal::User(id)) = id;
                ResourceId::new(id.as_str()).map_err(|_| Error::Input)?;
            }
        }
        unique(&self.actions, 43)?;
        unique(&self.resources, 100)?;
        let bucket = self.resources.contains(&Resource::Bucket);
        let object = self
            .resources
            .iter()
            .any(|r| !matches!(r, Resource::Bucket));
        for r in &self.resources {
            if let Resource::Prefix(p) = r {
                crate::storage::ObjectKey::new(p.as_str())?;
                if p.as_str().contains(['*', ':']) || p.as_str().ends_with('/') {
                    return Err(Error::Input);
                }
            }
        }
        let has = |s| self.actions.iter().any(|a| a.scope() == s);
        let broad = has(Scope::Global);
        if broad && self.actions.len() != 1
            || !broad && (bucket != has(Scope::Bucket) || object != has(Scope::Object))
        {
            return Err(Error::Scope);
        }
        condition::validate(self)?;
        Ok(broad || matches!(self.principals, Principals::Everyone))
    }
}

impl Policy {
    fn intent(&self) -> Result<Intent> {
        if let Some(id) = &self.id
            && (id.as_str().is_empty()
                || id.as_str().chars().count() > 280
                || id.as_str().chars().any(char::is_control))
        {
            return Err(Error::Input);
        }
        if !(1..=100).contains(&self.statements.len()) {
            return Err(Error::Limit);
        }
        let mut broad = false;
        for (i, s) in self.statements.iter().enumerate() {
            if s.sid.is_some() && self.statements.iter().take(i).any(|p| p.sid == s.sid) {
                return Err(Error::Input);
            }
            broad |= s.validate()?;
        }
        Ok(if broad {
            Intent::Publish
        } else {
            Intent::Security
        })
    }
}

impl<'a> Storage<'a> {
    /// Read and validate a policy, including all resources against this bucket.
    pub fn get_bucket_policy(self) -> Result<Request<'a, Policy>> {
        let mut d = self.plan(Action::GetBucketPolicy, Intent::Read, None, OK, LIMIT * 2)?;
        d.rules.media.clear();
        d.rules.media.push(MediaType::JSON);
        d.rules.media.push(MediaType::TEXT_PLAIN);
        d.finish(|d, r| codec::decode(d.client, r.body()))
    }

    /// Replace the policy. Global grants and wildcard principals require
    /// Publish; nothing is implicitly copied from an existing document.
    pub fn put_bucket_policy(self, policy: &Policy) -> Result<Request<'a, ()>> {
        let mut d = self.plan(Action::PutBucketPolicy, policy.intent()?, None, OK, 0)?;
        d.document("application/json", codec::encode(self, policy)?)?;
        d.empty()
    }

    /// Remove policy restrictions. Explicit removal intent is mandatory.
    pub fn delete_bucket_policy(self) -> Result<Request<'a, ()>> {
        self.plan(
            Action::DeleteBucketPolicy,
            Intent::RemoveProtection,
            None,
            DELETED,
            0,
        )?
        .empty()
    }

    /// Retrieve the public access status, not an access-block configuration.
    pub fn get_bucket_policy_status(self) -> Result<Request<'a, PolicyStatus>> {
        self.plan(
            Action::GetBucketPolicyStatus,
            Intent::Read,
            None,
            &[StatusCode::OK],
            4096,
        )?
        .finish(|_, r| {
            xml::document(
                r.body(),
                F::record("PolicyStatus", &[F::text("IsPublic")]),
                |n| {
                    Ok(PolicyStatus {
                        public: mutate::boolean(xml::required(n, "IsPublic")?.as_str())?,
                    })
                },
            )
        })
    }
}
