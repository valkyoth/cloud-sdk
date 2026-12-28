use super::*;
use crate::storage::bucket::{Owner, discover};
use alloc::vec::Vec;
use core::fmt::Write;

mod attributes;
mod codec;

/// Grant target. Group URIs are fixed protocol constants, not network addresses.
#[derive(Debug, Eq, PartialEq)]
pub enum Grantee {
    /// Canonical user UUID or canonical pair.
    User(Text),
    /// Every principal including anonymous users.
    AllUsers,
    /// All authenticated users.
    AuthenticatedUsers,
}

/// ACL rights. WRITE is bucket-only for explicit grants.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Permission {
    /// Read data or list the bucket.
    Read,
    /// Write to a bucket.
    Write,
    /// Read the ACL.
    ReadAcl,
    /// Replace the ACL.
    WriteAcl,
    /// Full permissions including ACL changes.
    FullControl,
}

impl Permission {
    fn token(self) -> &'static str {
        match self {
            Self::Read => "READ",
            Self::Write => "WRITE",
            Self::ReadAcl => "READ_ACP",
            Self::WriteAcl => "WRITE_ACP",
            Self::FullControl => "FULL_CONTROL",
        }
    }

    fn parse(value: &str) -> Result<Self> {
        [
            Self::Read,
            Self::Write,
            Self::ReadAcl,
            Self::WriteAcl,
            Self::FullControl,
        ]
        .into_iter()
        .find(|p| p.token() == value)
        .ok_or(Error::Response)
    }
}

/// One explicit permission.
#[derive(Debug, Eq, PartialEq)]
pub struct Grant {
    /// Principal.
    pub grantee: Grantee,
    /// One right.
    pub permission: Permission,
}

/// Checked XML ACL, preserving grant order.
#[derive(Debug)]
pub struct Acl {
    /// Canonical owner. Display names do not establish authorization.
    pub owner: Owner,
    /// Distinct grantee/permission pairs.
    pub grants: Vec<Grant>,
}

/// Documented canned permissions, not arbitrary ACL header strings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CannedAcl {
    /// Private.
    Private,
    /// Anyone may read.
    PublicRead,
    /// Anyone may read and write.
    PublicReadWrite,
    /// All authenticated principals may read.
    AuthenticatedRead,
    /// Grant read permission to the bucket owner (objects only).
    BucketOwnerRead,
    /// Grant full control to the bucket owner (objects only).
    BucketOwnerFullControl,
}

impl CannedAcl {
    fn setting(self, object: bool) -> Result<(&'static str, Intent)> {
        Ok(match self {
            Self::Private => ("private", Intent::Security),
            Self::PublicRead => ("public-read", Intent::Publish),
            Self::PublicReadWrite => ("public-read-write", Intent::Publish),
            Self::AuthenticatedRead => ("authenticated-read", Intent::Publish),
            Self::BucketOwnerRead if object => ("bucket-owner-read", Intent::Security),
            Self::BucketOwnerFullControl if object => {
                ("bucket-owner-full-control", Intent::Security)
            }
            _ => return Err(Error::Unsupported),
        })
    }
}

/// Mutually exclusive header and document forms.
#[derive(Clone, Copy)]
pub enum AclUpdate<'a> {
    /// Explicit canned ACL.
    Canned(CannedAcl),
    /// Whole XML replacement. Requires an independently bound expected owner.
    Replace(&'a Acl),
}

impl Acl {
    fn validate(&self, object: bool, writing: bool) -> Result<Intent> {
        discover::canonical(self.owner.id.as_str())?;
        if !(1..=100).contains(&self.grants.len()) {
            return Err(Error::Limit);
        }
        let mut owner = false;
        let mut broad = false;
        for (i, g) in self.grants.iter().enumerate() {
            if self.grants.iter().take(i).any(|p| p == g)
                || (object && g.permission == Permission::Write)
            {
                return Err(Error::Input);
            }
            if let Grantee::User(id) = &g.grantee {
                discover::canonical(id.as_str())?;
                if id == &self.owner.id && g.permission == Permission::FullControl {
                    owner = true;
                }
            } else {
                broad = true;
                if writing && !matches!(g.permission, Permission::Read | Permission::Write) {
                    return Err(Error::Unsupported);
                }
            }
        }
        if writing && !owner {
            return Err(Error::Consent);
        }
        Ok(if broad {
            Intent::Publish
        } else {
            Intent::Security
        })
    }
}

fn update<'a>(mut d: Data<'a>, acl: AclUpdate<'_>) -> Result<Request<'a, ()>> {
    let object = d.key.is_some();
    match acl {
        AclUpdate::Canned(canned) => {
            let (token, intent) = canned.setting(object)?;
            d.intent = intent;
            d.header("x-amz-acl", token)?;
        }
        AclUpdate::Replace(acl) => {
            if d.client.owner != Some(acl.owner.id.as_str()) {
                return Err(Error::Scope);
            }
            d.intent = acl.validate(object, true)?;
            d.document("application/xml", codec::encode(acl)?)?;
        }
    }
    d.empty()
}

impl<'a> Storage<'a> {
    /// Read the bucket ACL and verify the owner when independently supplied.
    pub fn get_bucket_acl(self) -> Result<Request<'a, Acl>> {
        self.plan(Action::GetBucketAcl, Intent::Read, None, OK, 128 * 1024)?
            .finish(|d, r| codec::decode(d, r.body()))
    }

    /// Set a canned or explicit bucket ACL; no automatic public grants.
    pub fn put_bucket_acl(self, acl: AclUpdate<'_>) -> Result<Request<'a, ()>> {
        update(
            self.plan(Action::PutBucketAcl, Intent::Security, None, OK, 0)?,
            acl,
        )
    }

    /// Retrieve an ACL for the selected version.
    pub fn get_object_acl(self, id: Object<'a>) -> Result<Request<'a, Acl>> {
        self.object(Action::GetObjectAcl, Intent::Read, id, OK, 128 * 1024)?
            .finish(|d, r| codec::decode(d, r.body()))
    }

    /// Replace object ACL, optionally scoped to a version.
    pub fn put_object_acl(self, id: Object<'a>, acl: AclUpdate<'_>) -> Result<Request<'a, ()>> {
        update(
            self.object(Action::PutObjectAcl, Intent::Security, id, OK, 0)?,
            acl,
        )
    }
}
