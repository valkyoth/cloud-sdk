use super::super::{request::Check, text::bounded};
use super::{
    Action, Error, Intent, OK, Request, Result, Storage, Text,
    xml::{self, opt},
};
use crate::{
    identity::{BucketName, Region, ResourceId},
    wire::{
        scalar::Timestamp,
        xml::{Field, Occurs},
    },
};
use alloc::vec::Vec;

/// A canonical service owner ID and optional human-readable label.
#[derive(Debug)]
pub struct Owner {
    /// Opaque identifier. Display names never establish ownership.
    pub id: Text,
    /// Optional display label.
    pub display_name: Option<Text>,
}

/// Bucket discovery record. Never used to infer the next destination.
#[derive(Debug)]
pub struct Bucket {
    /// Validated bucket name.
    pub name: Text,
    /// Checked creation timestamp.
    pub created: Timestamp,
    /// Region if present in the service response.
    pub region: Option<Region>,
}

/// One checked page of buckets.
#[derive(Debug)]
pub struct BucketPage {
    /// Account owner.
    pub owner: Owner,
    /// Bucket records in wire order.
    pub buckets: Vec<Bucket>,
    /// Opaque next token; no automatic continuation.
    pub next: Option<Text>,
}

/// Optional model pagination inputs. Defaults produce the documented GET /.
#[derive(Clone, Copy, Default)]
pub struct ListBuckets<'a> {
    /// Maximum 1000 per SDK page.
    pub max: Option<u16>,
    /// Opaque continuation from an earlier response.
    pub continuation: Option<&'a str>,
    /// Case-sensitive bucket-name prefix.
    pub prefix: Option<&'a str>,
    /// Filter by the bound region; never use another region's endpoint.
    pub regional: bool,
}

pub(in crate::storage) const OWNER: &[Field<'_>] = &[Field::text("ID"), opt("DisplayName")];
const LIST: Field<'_> = Field::record(
    "ListAllMyBucketsResult",
    &[
        Field::record("Owner", OWNER),
        Field::record(
            "Buckets",
            &[Field::record(
                "Bucket",
                &[
                    Field::text("Name"),
                    Field::text("CreationDate"),
                    opt("BucketRegion"),
                ],
            )
            .occurs(Occurs::Repeated)],
        ),
        opt("ContinuationToken"),
        opt("Prefix"),
    ],
);

pub(in crate::storage) fn canonical(value: &str) -> Result<()> {
    let (a, b) = value.split_once(':').unwrap_or((value, value));
    ResourceId::new(a).map_err(|_| Error::Input)?;
    ResourceId::new(b).map_err(|_| Error::Input)?;
    Ok(())
}

pub(in crate::storage) fn owner(node: xml::Node<'_, '_>, expected: Option<&str>) -> Result<Owner> {
    let id = xml::required(node, "ID")?;
    canonical(id.as_str()).map_err(|_| Error::Response)?;
    if expected.is_some_and(|e| e != id.as_str()) {
        return Err(Error::Scope);
    }
    Ok(Owner {
        id,
        display_name: xml::optional(node, "DisplayName")?,
    })
}

impl<'a> Storage<'a> {
    /// Bind an independently known canonical owner UUID or exact pair of UUIDs.
    /// The client never derives this expectation from a received response.
    pub fn with_expected_owner(mut self, value: &'a str) -> Result<Self> {
        canonical(value)?;
        self.owner = Some(value);
        Ok(self)
    }

    /// List owned buckets on the service root. Does not grant access to results.
    pub fn list_buckets(self, page: ListBuckets<'a>) -> Result<Request<'a, BucketPage>> {
        let mut data = self.plan(
            Action::ListBuckets,
            Intent::Read,
            None,
            OK,
            xml::DOCUMENT_LIMIT,
        )?;
        if let Some(n) = page.max {
            if !(1..=1000).contains(&n) {
                return Err(Error::Input);
            }
            data.query(
                "max-buckets",
                crate::wire::scalar::encode_u64(u64::from(n))?.as_str(),
            )?;
        }
        if let Some(token) = page.continuation {
            bounded(token, 1024)?;
            data.query("continuation-token", token)?;
        }
        if let Some(prefix) = page.prefix {
            bounded(prefix, 63)?;
            if !prefix
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
            {
                return Err(Error::Input);
            }
            data.query("prefix", prefix)?;
        }
        if page.regional {
            data.query("bucket-region", self.region.as_str())?;
        }
        data.check = Check::Buckets(page);
        data.finish(|data, response| {
            let Check::Buckets(p) = data.check else {
                return Err(Error::Scope);
            };
            xml::document(response.body(), LIST, |root| {
                let owner = owner(xml::child(root, "Owner")?, data.client.owner)?;
                if let Some(prefix) = xml::optional(root, "Prefix")?
                    && prefix.as_str() != p.prefix.unwrap_or_default()
                {
                    return Err(Error::Scope);
                }
                let next = xml::optional(root, "ContinuationToken")?;
                if let Some(token) = &next {
                    bounded(token.as_str(), 1024).map_err(|_| Error::Response)?;
                    if Some(token.as_str()) == p.continuation {
                        return Err(Error::Response);
                    }
                }
                let buckets = xml::many(
                    xml::child(root, "Buckets")?,
                    "Bucket",
                    usize::from(p.max.unwrap_or(1000)),
                    |b| {
                        let name = xml::required(b, "Name")?;
                        BucketName::new(name.as_str()).map_err(|_| Error::Response)?;
                        let created = Timestamp::parse(xml::required(b, "CreationDate")?.as_str())?;
                        let region = xml::optional(b, "BucketRegion")?
                            .map(|v| Region::parse(v.as_str()))
                            .transpose()
                            .map_err(|_| Error::Scope)?;
                        if p.regional && region.is_some_and(|r| r != data.client.region)
                            || !name.as_str().starts_with(p.prefix.unwrap_or_default())
                        {
                            return Err(Error::Scope);
                        }
                        Ok(Bucket {
                            name,
                            created,
                            region,
                        })
                    },
                )?;
                let mut names = super::super::text::reserve(buckets.len())?;
                names.extend(buckets.iter().map(|b| b.name.as_str()));
                names.sort_unstable();
                if names.windows(2).any(|p| p.first() == p.last()) {
                    return Err(Error::Response);
                }
                Ok(BucketPage {
                    owner,
                    buckets,
                    next,
                })
            })
        })
    }
}
