use super::*;
use crate::{storage::bucket::Versioning, wire::scalar::Timestamp};

/// S3 retention modes. Compliance cannot be bypassed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    /// Retention can only be extended.
    Compliance,
    /// Relaxation requires separate bypass approval and server permissions.
    Governance,
}

impl Mode {
    pub(in crate::storage) fn token(self) -> &'static str {
        match self {
            Self::Compliance => "COMPLIANCE",
            Self::Governance => "GOVERNANCE",
        }
    }

    fn parse(node: xml::Node<'_, '_>) -> Result<Self> {
        match xml::required(node, "Mode")?.as_str() {
            "COMPLIANCE" => Ok(Self::Compliance),
            "GOVERNANCE" => Ok(Self::Governance),
            _ => Err(Error::Response),
        }
    }
}

/// Exactly one positive retention period unit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Period {
    /// Whole days after object creation.
    Days(u32),
    /// Whole years after object creation.
    Years(u32),
}

impl Period {
    fn checked(self) -> Result<(&'static str, u32)> {
        let (name, n) = match self {
            Self::Days(d) => ("Days", d),
            Self::Years(y) => ("Years", y),
        };
        if n == 0 || i32::try_from(n).is_err() {
            return Err(Error::Input);
        }
        Ok((name, n))
    }
}

/// Default rule for subsequently created object versions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DefaultRetention {
    /// Mode of the default rule.
    pub mode: Mode,
    /// Positive duration.
    pub period: Period,
}

/// Object Lock enabled; no disabled or reversible variant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Lock {
    /// Optional default rule. None removes the default, not Object Lock.
    pub default: Option<DefaultRetention>,
}

/// Explicit legal hold, independent of expiration-based retention.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Hold {
    /// Protect indefinitely.
    On,
    /// Remove protection from the selected version.
    Off,
}

impl Hold {
    pub(in crate::storage) fn token(self) -> &'static str {
        match self {
            Self::On => "ON",
            Self::Off => "OFF",
        }
    }
}

/// Absolute retention for one version.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Retention {
    /// Retention strength.
    pub mode: Mode,
    /// Exact UTC instant.
    pub until: Timestamp,
}

/// Confirmed prior state and desired replacement. The observation does not
/// replace server checks; there is no compare-and-swap on this API.
#[derive(Clone, Copy, Debug)]
pub struct RetentionUpdate {
    /// Independently observed prior rule, or None for a first assignment.
    pub current: Option<Retention>,
    /// Requested rule.
    pub desired: Retention,
    /// Set only for a deliberate governance relaxation.
    pub bypass_governance: bool,
}

impl RetentionUpdate {
    fn intent(self) -> Result<Intent> {
        let bypass = if let Some(current) = self.current {
            if current == self.desired {
                return Err(Error::Input);
            }
            let shorter = self.desired.until < current.until;
            if current.mode == Mode::Compliance
                && (shorter || self.desired.mode != Mode::Compliance)
            {
                return Err(Error::Consent);
            }
            if shorter && self.desired.mode == Mode::Compliance {
                // Do not combine irreversible mode escalation with a bypass.
                return Err(Error::Consent);
            }
            shorter
        } else {
            false
        };
        if bypass != self.bypass_governance {
            return Err(Error::Consent);
        }
        Ok(if bypass {
            Intent::BypassGovernance
        } else if self.desired.mode == Mode::Compliance {
            Intent::Irreversible
        } else {
            Intent::Security
        })
    }
}

const LOCK: F<'_> = F::record(
    "ObjectLockConfiguration",
    &[
        F::text("ObjectLockEnabled"),
        F::record(
            "Rule",
            &[F::record(
                "DefaultRetention",
                &[F::text("Mode"), opt("Days"), opt("Years")],
            )],
        )
        .occurs(Occurs::Optional),
    ],
);
const HOLD: F<'_> = F::record("LegalHold", &[F::text("Status")]);
const RETENTION: F<'_> = F::record("Retention", &[F::text("Mode"), F::text("RetainUntilDate")]);

fn parse_default(rule: xml::Node<'_, '_>) -> Result<DefaultRetention> {
    let d = xml::child(rule, "DefaultRetention")?;
    let period = match (d.single("Days")?, d.single("Years")?) {
        (Some(n), None) => Period::Days(xml::number(n)?),
        (None, Some(n)) => Period::Years(xml::number(n)?),
        _ => return Err(Error::Response),
    };
    period.checked().map_err(|_| Error::Response)?;
    Ok(DefaultRetention {
        mode: Mode::parse(d)?,
        period,
    })
}

impl<'a> Storage<'a> {
    /// Conservatively retain an observation that Object Lock was enabled.
    /// Once bound this client cannot prepare versioning suspension.
    #[must_use]
    pub const fn with_object_lock(mut self) -> Self {
        self.locked = true;
        self
    }

    /// Read bucket Object Lock state. Unknown modes never map to Governance.
    pub fn get_object_lock_configuration(self) -> Result<Request<'a, Lock>> {
        self.plan(
            Action::GetObjectLockConfiguration,
            Intent::Read,
            None,
            OK,
            8192,
        )?
        .finish(|_, r| {
            xml::document(r.body(), LOCK, |root| {
                if xml::required(root, "ObjectLockEnabled")?.as_str() != "Enabled" {
                    return Err(Error::Response);
                }
                Ok(Lock {
                    default: root.single("Rule")?.map(parse_default).transpose()?,
                })
            })
        })
    }

    /// Enable lock or replace the default. Requires a confirmed versioned
    /// bucket and irreversible intent. Does not implicitly enable versioning.
    pub fn put_object_lock_configuration(
        self,
        versioning: Versioning,
        lock: Lock,
    ) -> Result<Request<'a, ()>> {
        if versioning != Versioning::Enabled {
            return Err(Error::Consent);
        }
        let mut d = self.plan(
            Action::PutObjectLockConfiguration,
            Intent::Irreversible,
            None,
            OK,
            0,
        )?;
        let mut doc = Document::new("ObjectLockConfiguration")?;
        doc.leaf("ObjectLockEnabled", "Enabled")?;
        if let Some(rule) = lock.default {
            doc.start("Rule")?;
            doc.start("DefaultRetention")?;
            doc.leaf("Mode", rule.mode.token())?;
            let (name, n) = rule.period.checked()?;
            doc.number(name, n)?;
            doc.end()?;
            doc.end()?;
        }
        d.document("application/xml", doc.finish(LOCK)?)?;
        d.empty()
    }

    /// Inspect the legal hold on the current or a specific version.
    pub fn get_object_legal_hold(self, id: Object<'a>) -> Result<Request<'a, Hold>> {
        self.object(Action::GetObjectLegalHold, Intent::Read, id, OK, 4096)?
            .finish(|_, r| {
                xml::document(r.body(), HOLD, |root| {
                    match xml::required(root, "Status")?.as_str() {
                        "ON" => Ok(Hold::On),
                        "OFF" => Ok(Hold::Off),
                        _ => Err(Error::Response),
                    }
                })
            })
    }

    /// Change a legal hold only on an explicit version. Removal has separate intent.
    pub fn put_object_legal_hold(self, id: Object<'a>, hold: Hold) -> Result<Request<'a, ()>> {
        if id.version.is_none() {
            return Err(Error::Input);
        }
        let intent = if hold == Hold::On {
            Intent::Security
        } else {
            Intent::RemoveProtection
        };
        let mut d = self.object(Action::PutObjectLegalHold, intent, id, OK, 0)?;
        let mut doc = Document::new("LegalHold")?;
        doc.leaf("Status", hold.token())?;
        d.document("application/xml", doc.finish(HOLD)?)?;
        d.empty()
    }

    /// Inspect a version's retention mode and absolute deadline.
    pub fn get_object_retention(self, id: Object<'a>) -> Result<Request<'a, Retention>> {
        self.object(Action::GetObjectRetention, Intent::Read, id, OK, 4096)?
            .finish(|_, r| {
                xml::document(r.body(), RETENTION, |root| {
                    Ok(Retention {
                        mode: Mode::parse(root)?,
                        until: Timestamp::parse(xml::required(root, "RetainUntilDate")?.as_str())?,
                    })
                })
            })
    }

    /// Apply a checked future deadline through the entire approved window.
    pub fn put_object_retention(
        self,
        id: Object<'a>,
        update: RetentionUpdate,
    ) -> Result<Request<'a, ()>> {
        if id.version.is_none() {
            return Err(Error::Input);
        }
        let mut d = self.object(Action::PutObjectRetention, update.intent()?, id, OK, 0)?;
        if update.bypass_governance {
            d.header("x-amz-bypass-governance-retention", "true")?;
        }
        let mut doc = Document::new("Retention")?;
        doc.leaf("Mode", update.desired.mode.token())?;
        doc.leaf("RetainUntilDate", update.desired.until.encode()?.as_str())?;
        d.check = Check::Future(update.desired.until);
        d.document("application/xml", doc.finish(RETENTION)?)?;
        d.empty()
    }
}
