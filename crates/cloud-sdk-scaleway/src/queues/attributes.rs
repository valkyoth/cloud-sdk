use super::{QueueUrl, Redrive, RedrivePolicy};
use crate::messaging::{
    Error, Fields, Node, Protected, QueueArn, Scope, boolean, child, key, leaf, number, operation,
    required,
};
use crate::wire::xml::{Field, Occurs};

/// Writable settings, shared by create and update. Omitted fields are never
/// serialized as zero, false or a policy removal.
#[derive(Clone, Copy, Debug, Default)]
pub struct QueueSettings<'a> {
    /// Creation-only queue type. Must be true for a .fifo name.
    pub fifo: Option<bool>,
    /// FIFO only.
    pub content_based_deduplication: Option<bool>,
    /// 1024 through 262144 bytes.
    pub maximum_message_size: Option<u32>,
    /// 60 seconds through fourteen days.
    pub message_retention_period: Option<u32>,
    /// 0..=20 seconds.
    pub receive_wait_seconds: Option<u8>,
    /// 1..=43200 seconds. Zero is only a per-receipt release operation.
    pub visibility_timeout: Option<u32>,
    /// Explicit dead-letter routing change.
    pub redrive: Option<Redrive<'a>>,
}

fn bounded(value: u32, min: u32, max: u32) -> Result<u32, Error> {
    (min..=max)
        .contains(&value)
        .then_some(value)
        .ok_or(Error::Invalid)
}

impl QueueSettings<'_> {
    pub(super) fn add(
        self,
        fields: &mut Fields<'_>,
        name: &str,
        create: bool,
    ) -> Result<(), Error> {
        let fifo = name.ends_with(".fifo");
        if (!create && self.fifo.is_some())
            || (create && self.fifo.unwrap_or(false) != fifo)
            || (!fifo && self.content_based_deduplication.is_some())
        {
            return Err(Error::Invalid);
        }
        let mut count = 0_usize;
        let scope = fields.scope;
        let mut add = |attr: &'static str, value: Protected| {
            count = count.checked_add(1).ok_or(Error::Limit)?;
            fields.add(&key(format_args!("Attribute.{count}.Name"))?, attr)?;
            fields.owned(&key(format_args!("Attribute.{count}.Value"))?, value)
        };
        for (attr, flag) in [
            ("FifoQueue", self.fifo),
            (
                "ContentBasedDeduplication",
                self.content_based_deduplication,
            ),
        ] {
            if let Some(value) = flag {
                add(
                    attr,
                    Protected::new(if value { "true" } else { "false" }, 5)?,
                )?;
            }
        }
        for (attr, value, min, max) in [
            (
                "MaximumMessageSize",
                self.maximum_message_size,
                1024,
                262_144,
            ),
            (
                "MessageRetentionPeriod",
                self.message_retention_period,
                60,
                1_209_600,
            ),
            (
                "ReceiveMessageWaitTimeSeconds",
                self.receive_wait_seconds.map(u32::from),
                0,
                20,
            ),
            ("VisibilityTimeout", self.visibility_timeout, 1, 43_200),
        ] {
            if let Some(value) = value {
                bounded(value, min, max)?;
                add(
                    attr,
                    Protected::from_owned(crate::messaging::render(format_args!("{value}"), 10)?),
                )?;
            }
        }
        if let Some(redrive) = self.redrive {
            add("RedrivePolicy", redrive.value(scope, name, create)?)?;
        }
        if !create && count == 0 {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}

/// Update only the selected mutable attributes.
pub struct SetQueueAttributes<'a> {
    /// Exact queue.
    pub queue: &'a QueueUrl,
    /// Nonempty patch; queue type is immutable.
    pub settings: QueueSettings<'a>,
}

impl SetQueueAttributes<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.queue.add(fields)?;
        self.settings.add(fields, self.queue.name(), false)
    }
}
operation!(SetQueueAttributes<'_>, SetQueueAttributes);

macro_rules! names {
    ($($name:ident),*) => {
        /// Admitted GetQueueAttributes selectors. Read-only names cannot be
        /// passed as writable configuration.
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum AttributeName {
            $(
                #[doc = concat!("Select ", stringify!($name), ".")]
                $name,
            )*
        }

        impl AttributeName {
            /// The exact wire name.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self { $(Self::$name => stringify!($name),)* }
            }

            fn parse(value: &str) -> Result<Self, Error> {
                match value {
                    $(stringify!($name) => Ok(Self::$name),)*
                    _ => Err(Error::Unsupported),
                }
            }
        }
    };
}

names!(
    All,
    ApproximateNumberOfMessages,
    ApproximateNumberOfMessagesNotVisible,
    ContentBasedDeduplication,
    CreatedTimestamp,
    FifoQueue,
    MaximumMessageSize,
    MessageRetentionPeriod,
    QueueArn,
    ReceiveMessageWaitTimeSeconds,
    RedrivePolicy,
    VisibilityTimeout
);

/// The queue timeout observed in a checked GetQueueAttributes response.
/// Re-read it after a setting change. The service remains authoritative.
#[derive(Debug)]
pub struct QueueVisibility {
    queue: QueueUrl,
    seconds: u32,
}

impl QueueVisibility {
    /// Observed timeout in seconds.
    #[must_use]
    pub const fn seconds(&self) -> u32 {
        self.seconds
    }

    pub(super) fn for_queue(&self, queue: &QueueUrl) -> Result<u32, Error> {
        if self.queue != *queue {
            return Err(Error::Mismatch);
        }
        Ok(self.seconds)
    }
}

/// Read-only checked metadata. Absence is never treated as a zero quantity.
#[derive(Debug, Default)]
pub struct QueueAttributes {
    /// Approximate available messages.
    pub approximate_messages: Option<u64>,
    /// Scaleway counts delivered messages until deletion, even after expiry.
    pub approximate_not_visible: Option<u64>,
    /// Content-based FIFO deduplication.
    pub content_based_deduplication: Option<bool>,
    /// Creation time in Unix seconds.
    pub created_timestamp: Option<u64>,
    /// Queue type, checked against the name.
    pub fifo: Option<bool>,
    /// Maximum message bytes.
    pub maximum_message_size: Option<u32>,
    /// Message retention seconds.
    pub message_retention_period: Option<u32>,
    /// ARN matching this exact queue.
    pub arn: Option<QueueArn>,
    /// Default long-poll duration.
    pub receive_wait_seconds: Option<u32>,
    /// Configured dead-letter routing.
    pub redrive: Option<RedrivePolicy>,
    /// Current queue visibility, bound to this queue.
    pub visibility_timeout: Option<QueueVisibility>,
}

/// Query only selected queue attributes. An empty slice requests none.
pub struct GetQueueAttributes<'a> {
    /// Exact queue.
    pub queue: &'a QueueUrl,
    /// Unique selectors; All must stand alone.
    pub names: &'a [AttributeName],
}

impl GetQueueAttributes<'_> {
    fn fields<'a>(&'a self, fields: &mut Fields<'a>) -> Result<(), Error> {
        self.queue.add(fields)?;
        if self.names.len() > 12
            || (self.names.len() > 1 && self.names.contains(&AttributeName::All))
        {
            return Err(Error::Invalid);
        }
        for (i, attr) in self.names.iter().enumerate() {
            if self.names.iter().take(i).any(|n| n == attr) {
                return Err(Error::Duplicate);
            }
            let n = i.checked_add(1).ok_or(Error::Limit)?;
            fields.add(&key(format_args!("AttributeName.{n}"))?, attr.name())?;
        }
        Ok(())
    }

    fn parse(&self, scope: Scope, node: Node<'_, '_>) -> Result<QueueAttributes, Error> {
        use AttributeName as A;
        let mut result = QueueAttributes::default();
        let mut seen = 0_u16;
        for entry in node.children() {
            let name = A::parse(required(entry, "Name", 64)?.raw())?;
            if !self.names.contains(&A::All) && !self.names.contains(&name) {
                return Err(Error::Mismatch);
            }
            let mask = 1_u16.checked_shl(name as u32).ok_or(Error::Limit)?;
            if seen & mask != 0 {
                return Err(Error::Duplicate);
            }
            seen |= mask;
            leaf(child(entry, "Value")?, 2048, |v| {
                match name {
                    A::All => return Err(Error::Response),
                    A::ApproximateNumberOfMessages => {
                        result.approximate_messages = Some(number(v)?)
                    }
                    A::ApproximateNumberOfMessagesNotVisible => {
                        result.approximate_not_visible = Some(number(v)?)
                    }
                    A::ContentBasedDeduplication => {
                        let enabled = boolean(v)?;
                        if enabled && !self.queue.fifo() {
                            return Err(Error::Mismatch);
                        }
                        result.content_based_deduplication = Some(enabled);
                    }
                    A::CreatedTimestamp => result.created_timestamp = Some(number(v)?),
                    A::FifoQueue => {
                        let fifo = boolean(v)?;
                        if fifo != self.queue.fifo() {
                            return Err(Error::Mismatch);
                        }
                        result.fifo = Some(fifo);
                    }
                    A::MaximumMessageSize => {
                        result.maximum_message_size = Some(bounded(number(v)?, 1024, 262_144)?)
                    }
                    A::MessageRetentionPeriod => {
                        result.message_retention_period = Some(bounded(number(v)?, 60, 1_209_600)?)
                    }
                    A::QueueArn => {
                        let arn = QueueArn::parse(scope, v)?;
                        if arn.name() != self.queue.name() {
                            return Err(Error::Mismatch);
                        }
                        result.arn = Some(arn);
                    }
                    A::ReceiveMessageWaitTimeSeconds => {
                        result.receive_wait_seconds = Some(bounded(number(v)?, 0, 20)?)
                    }
                    A::RedrivePolicy if v.is_empty() => {}
                    A::RedrivePolicy => result.redrive = Some(RedrivePolicy::parse(self.queue, v)?),
                    A::VisibilityTimeout => {
                        result.visibility_timeout = Some(QueueVisibility {
                            queue: QueueUrl::parse(scope, self.queue.as_str())?,
                            seconds: bounded(number(v)?, 1, 43_200)?,
                        })
                    }
                }
                Ok(())
            })?;
        }
        Ok(result)
    }
}

operation!(
    GetQueueAttributes<'_>,
    GetQueueAttributes,
    QueueAttributes,
    &[
        Field::record("Attribute", &[Field::text("Name"), Field::text("Value")])
            .occurs(Occurs::Repeated),
    ]
);
