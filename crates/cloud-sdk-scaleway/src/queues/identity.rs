use super::QueueSettings;
use crate::messaging::{
    Error, Fields, Node, Scope, child, copy, leaf, operation, push, valid_name,
};
use crate::wire::{
    aws_query::Service,
    xml::{Field, Occurs},
};
use crate::{endpoint::ReturnedUrl, identity::ResourceName};
use alloc::{string::String, vec::Vec};
use core::fmt;

/// A queue URL bound to an exact Scaleway HTTPS origin, project and name.
/// This value is never used as a transport destination.
#[derive(Eq, PartialEq)]
pub struct QueueUrl {
    scope: Scope,
    url: String,
}

impl QueueUrl {
    fn verify(scope: Scope, url: &str, expected: &str) -> Result<(), Error> {
        let destination = scope.destination(Service::Sqs)?;
        if url
            .strip_prefix("https://")
            .and_then(|s| s.split_once('/'))
            .map(|(host, _)| host)
            != Some(destination.identity().host())
        {
            return Err(Error::Scope);
        }
        let name = ResourceName::new(expected).map_err(|_| Error::Scope)?;
        let mut path = [0; 128];
        let target = destination
            .queue_target(name, &mut path)
            .map_err(|_| Error::Scope)?;
        ReturnedUrl::new(url)
            .and_then(|value| value.verify_target(target))
            .map_err(|_| Error::Scope)
    }

    /// Require the literal canonical URL with exactly two path components:
    /// `https://sqs.mnq.REGION.scaleway.com/project-UUID/QUEUE`.
    pub fn parse(scope: Scope, url: &str) -> Result<Self, Error> {
        if url.len() > 256 {
            return Err(Error::Limit);
        }
        let name = url.rsplit('/').next().ok_or(Error::Scope)?;
        Self::verify(scope, url, name)?;
        Ok(Self {
            scope,
            url: copy(url)?,
        })
    }

    /// The validated scope.
    #[must_use]
    pub const fn scope(&self) -> Scope {
        self.scope
    }

    /// Borrow the exact wire identity.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.url
    }

    /// The exact, case-sensitive queue name.
    #[must_use]
    pub fn name(&self) -> &str {
        self.url.rsplit('/').next().unwrap_or_default()
    }

    /// Whether this name has the required FIFO suffix.
    #[must_use]
    pub fn fifo(&self) -> bool {
        self.name().ends_with(".fifo")
    }

    pub(super) fn add<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        fields.scope.check(self.scope)?;
        fields.add("QueueUrl", self.as_str())
    }
}

impl fmt::Debug for QueueUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("QueueUrl([redacted])")
    }
}

fn lookup(scope: Scope, node: Node<'_, '_>, name: &str) -> Result<QueueUrl, Error> {
    let queue = leaf(child(node, "QueueUrl")?, 256, |s| QueueUrl::parse(scope, s))?;
    if queue.name() != name {
        return Err(Error::Mismatch);
    }
    QueueUrl::verify(scope, queue.as_str(), name)?;
    Ok(queue)
}

/// Create a queue using the admitted writable attributes. Tags are unsupported.
pub struct CreateQueue<'a> {
    /// 1..=80 characters, ending in .fifo exactly for FIFO resources.
    pub name: &'a str,
    /// Explicit creation settings. Omitted values remain service defaults.
    pub settings: QueueSettings<'a>,
}

impl CreateQueue<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        if !valid_name(self.name, 80) {
            return Err(Error::Invalid);
        }
        fields.add("QueueName", self.name)?;
        self.settings.add(fields, self.name, true)
    }

    fn parse(&self, scope: Scope, node: Node<'_, '_>) -> Result<QueueUrl, Error> {
        lookup(scope, node, self.name)
    }
}

operation!(
    CreateQueue<'_>,
    CreateQueue,
    QueueUrl,
    &[Field::text("QueueUrl")]
);

/// Resolve a queue in the selected project, never another owner's queue.
pub struct GetQueueUrl<'a> {
    /// Exact queue name.
    pub name: &'a str,
    /// Optional explicit `project-UUID`, required to match the bound project.
    pub owner: Option<&'a str>,
}

impl GetQueueUrl<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        if !valid_name(self.name, 80) {
            return Err(Error::Invalid);
        }
        fields.add("QueueName", self.name)?;
        if let Some(owner) = self.owner {
            if !fields.scope.owns(owner) {
                return Err(Error::Scope);
            }
            fields.add("QueueOwnerAWSAccountId", owner)?;
        }
        Ok(())
    }

    fn parse(&self, scope: Scope, node: Node<'_, '_>) -> Result<QueueUrl, Error> {
        lookup(scope, node, self.name)
    }
}

operation!(
    GetQueueUrl<'_>,
    GetQueueUrl,
    QueueUrl,
    &[Field::text("QueueUrl")]
);

/// List queues under an optional name prefix. No pagination parameters are admitted.
pub struct ListQueues<'a> {
    /// Optional, nonempty queue-name prefix.
    pub prefix: Option<&'a str>,
}

impl ListQueues<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        if let Some(prefix) = self.prefix {
            if prefix.len() > 80 {
                return Err(Error::Limit);
            }
            let (stem, partial) = prefix.split_once('.').unwrap_or((prefix, ""));
            if !valid_name(stem, 80) || !"fifo".starts_with(partial) {
                return Err(Error::Invalid);
            }
            fields.add("QueueNamePrefix", prefix)?;
        }
        Ok(())
    }

    fn parse(&self, scope: Scope, node: Node<'_, '_>) -> Result<Vec<QueueUrl>, Error> {
        let mut queues = Vec::new();
        for element in node.children() {
            let queue = leaf(element, 256, |text| QueueUrl::parse(scope, text))?;
            if self
                .prefix
                .is_some_and(|prefix| !queue.name().starts_with(prefix))
            {
                return Err(Error::Mismatch);
            }
            if queues.contains(&queue) {
                return Err(Error::Duplicate);
            }
            push(&mut queues, queue, 1000)?;
        }
        Ok(queues)
    }
}

operation!(
    ListQueues<'_>,
    ListQueues,
    Vec<QueueUrl>,
    &[Field::text("QueueUrl").occurs(Occurs::Repeated)]
);

/// Delete the exact queue and its contents.
pub struct DeleteQueue<'a> {
    /// Queue being permanently deleted.
    pub queue: &'a QueueUrl,
}

impl DeleteQueue<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.queue.add(fields)
    }
}
operation!(DeleteQueue<'_>, DeleteQueue);

/// Purge the exact queue. Never retry a possibly delivered purge automatically.
pub struct PurgeQueue<'a> {
    /// Queue whose messages will be removed.
    pub queue: &'a QueueUrl,
}

impl PurgeQueue<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.queue.add(fields)
    }
}
operation!(PurgeQueue<'_>, PurgeQueue);
