use cloud_sdk::{ServiceId, service_id};
use core::fmt;

use super::{IdentityError, ProjectId, Region, ResourceId, ResourceName};

/// The resource addressed by a Scaleway messaging ARN.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MessagingResource<'a> {
    /// A named SQS queue.
    Queue(ResourceName<'a>),
    /// A named SNS topic.
    Topic(ResourceName<'a>),
    /// An SNS subscription belonging to one named topic.
    Subscription {
        /// Parent topic name.
        topic: ResourceName<'a>,
        /// Subscription UUID.
        id: ResourceId<'a>,
    },
}

/// A Scaleway messaging ARN, not an AWS ARN, SRN or network destination.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct MessagingArn<'a> {
    value: &'a str,
    region: Region,
    project: ProjectId<'a>,
    resource: MessagingResource<'a>,
}

impl<'a> MessagingArn<'a> {
    /// Parses the `arn:scw` partition, exact service, region, account and resource.
    pub fn parse(value: &'a str) -> Result<Self, IdentityError> {
        use IdentityError::InvalidMessagingArn as Invalid;
        // A 256-byte topic may also carry a subscription UUID.
        if value.len() > 512 {
            return Err(Invalid);
        }
        let mut parts = value.strip_prefix("arn:scw:").ok_or(Invalid)?.split(':');
        let service = parts.next().ok_or(Invalid)?;
        let region = Region::parse(parts.next().ok_or(Invalid)?)?;
        if !matches!(region, Region::FrPar | Region::NlAms) {
            return Err(Invalid);
        }
        let owner = parts
            .next()
            .and_then(|p| p.strip_prefix("project-"))
            .ok_or(Invalid)?;
        let project = ProjectId::new(owner)?;
        let name = ResourceName::new(parts.next().ok_or(Invalid)?)?;
        if !valid_name(name.as_str(), if service == "sns" { 256 } else { 80 }) {
            return Err(Invalid);
        }
        let resource = match (service, parts.next()) {
            ("sqs", None) => MessagingResource::Queue(name),
            ("sns", None) => MessagingResource::Topic(name),
            ("sns", Some(id)) => MessagingResource::Subscription {
                topic: name,
                id: ResourceId::new(id)?,
            },
            _ => return Err(Invalid),
        };
        if parts.next().is_some() {
            return Err(Invalid);
        }
        Ok(Self {
            value,
            region,
            project,
            resource,
        })
    }

    /// Returns the complete validated wire value.
    #[must_use]
    pub const fn as_str(self) -> &'a str {
        self.value
    }

    /// Returns the exact issuing service.
    #[must_use]
    pub const fn service(self) -> ServiceId {
        match self.resource {
            MessagingResource::Queue(_) => service_id!("sqs"),
            MessagingResource::Topic(_) | MessagingResource::Subscription { .. } => {
                service_id!("sns")
            }
        }
    }

    /// Returns the region in the ARN.
    #[must_use]
    pub const fn region(self) -> Region {
        self.region
    }

    /// Returns the project in the ARN.
    #[must_use]
    pub const fn project(self) -> ProjectId<'a> {
        self.project
    }

    /// Returns the typed queue, topic or subscription identity.
    #[must_use]
    pub const fn resource(self) -> MessagingResource<'a> {
        self.resource
    }
}

impl fmt::Debug for MessagingArn<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MessagingArn([redacted])")
    }
}

pub(crate) fn valid_messaging_name(name: &str) -> bool {
    valid_name(name, 80)
}

fn valid_name(name: &str, limit: usize) -> bool {
    let stem = name.strip_suffix(".fifo").unwrap_or(name);
    name.len() <= limit
        && !stem.is_empty()
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// Independent product-credential permissions, never proof of a current grant.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MessagingPermissions {
    /// Manage queues or topics.
    pub can_manage: bool,
    /// Send or publish messages.
    pub can_publish: bool,
    /// Receive, acknowledge or subscribe.
    pub can_receive: bool,
}
