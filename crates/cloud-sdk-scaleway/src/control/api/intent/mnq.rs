//! MNQ v1beta1 service control. Product credentials are not X-Auth-Token credentials.
use super::*;
pub use crate::identity::MessagingPermissions;
use crate::identity::Region;

mod handoff;
mod result;

/// Which independent regional service the operator reviewed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MessagingProtocol {
    /// Queues.
    Sqs,
    /// Topics and Events.
    Sns,
}

impl MessagingProtocol {
    fn destination(self, project: ProjectId<'_>, region: Region) -> Result<Destination<'_>> {
        match self {
            Self::Sqs => Destination::sqs(project, region),
            Self::Sns => Destination::sns(project, region),
        }
        .map_err(|_| ContractError::Route)
    }

    fn key(self) -> &'static str {
        match self {
            Self::Sqs => "sqs_credentials_id",
            Self::Sns => "sns_credentials_id",
        }
    }

    fn rows(self) -> &'static str {
        match self {
            Self::Sqs => "sqs_credentials",
            Self::Sns => "sns_credentials",
        }
    }
}

/// One management decision. Never inferred from the request or proof of a server grant.
#[derive(Clone, Copy)]
pub enum MessagingReview<'a> {
    /// Activate a service after reviewing prices and planned usage.
    Activate,
    /// Accept interruption and possible data loss after inventorying dependents.
    Deactivate,
    /// Provision credentials with precisely these rights.
    Issue(MessagingPermissions),
    /// Change the name or permissions. Review all effective grants, including
    /// unchanged ones, after an independent read of the current credential.
    Change {
        /// Approved product credential ID.
        id: &'a str,
        /// Complete expected permissions after the change.
        permissions: MessagingPermissions,
    },
    /// Permanently revoke only this product credential.
    Revoke(&'a str),
}

impl<'a> Intent<'a> {
    /// Bind one decision to an exact product, project and region.
    pub const fn messaging(
        mut self,
        project: ProjectId<'a>,
        region: Region,
        service: MessagingProtocol,
        review: MessagingReview<'a>,
    ) -> Self {
        self.approval = Approval::Messaging(project, region, service, review);
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Activate,
    Deactivate,
    Info,
    List,
    Get,
    Create,
    Update,
    Revoke,
}

fn select(spec: &Spec) -> Result<(MessagingProtocol, Action)> {
    use Action::*;
    use MessagingProtocol::*;
    match spec.key {
        "mnq/v1beta1/SqsApi/ActivateSqs" => Ok((Sqs, Activate)),
        "mnq/v1beta1/SqsApi/DeactivateSqs" => Ok((Sqs, Deactivate)),
        "mnq/v1beta1/SqsApi/GetSqsInfo" => Ok((Sqs, Info)),
        "mnq/v1beta1/SqsApi/ListSqsCredentials" => Ok((Sqs, List)),
        "mnq/v1beta1/SqsApi/CreateSqsCredentials" => Ok((Sqs, Create)),
        "mnq/v1beta1/SqsApi/GetSqsCredentials" => Ok((Sqs, Get)),
        "mnq/v1beta1/SqsApi/UpdateSqsCredentials" => Ok((Sqs, Update)),
        "mnq/v1beta1/SqsApi/DeleteSqsCredentials" => Ok((Sqs, Revoke)),
        "mnq/v1beta1/SnsApi/ActivateSns" => Ok((Sns, Activate)),
        "mnq/v1beta1/SnsApi/DeactivateSns" => Ok((Sns, Deactivate)),
        "mnq/v1beta1/SnsApi/GetSnsInfo" => Ok((Sns, Info)),
        "mnq/v1beta1/SnsApi/ListSnsCredentials" => Ok((Sns, List)),
        "mnq/v1beta1/SnsApi/CreateSnsCredentials" => Ok((Sns, Create)),
        "mnq/v1beta1/SnsApi/GetSnsCredentials" => Ok((Sns, Get)),
        "mnq/v1beta1/SnsApi/UpdateSnsCredentials" => Ok((Sns, Update)),
        "mnq/v1beta1/SnsApi/DeleteSnsCredentials" => Ok((Sns, Revoke)),
        _ => Err(ContractError::Route),
    }
}

const PROTOCOLS: &str = "mnq/v1beta1/ConsoleApi/GetProtocols";

fn id(value: &str) -> Result<()> {
    // The source declares an opaque string, not a UUID.
    if value.is_empty()
        || value.len() > 128
        || matches!(value, "." | "..")
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn region(s: Subject<'_>) -> Result<Region> {
    match s.destination.locality() {
        Locality::Regional(r) => Ok(r),
        _ => Err(ContractError::Route),
    }
}

fn permissions(s: Subject<'_>, expected: MessagingPermissions, create: bool) -> Result<()> {
    let Some(part) = s.get("permissions") else {
        return if !create && s.get("name").is_some() {
            Ok(())
        } else {
            Err(ContractError::Missing)
        };
    };
    let Part::Object(fields) = part else {
        return Err(ContractError::Value);
    };
    if fields.is_empty() {
        return Err(ContractError::Missing);
    }
    for (name, allowed) in [
        ("can_publish", expected.can_publish),
        ("can_receive", expected.can_receive),
        ("can_manage", expected.can_manage),
    ] {
        match input::find(fields, Location::Body, name) {
            None if !create => (),
            None => return Err(ContractError::Missing),
            Some(Part::Bool(value)) if *value == allowed => (),
            Some(Part::Bool(_)) => return Err(ContractError::Intent),
            Some(_) => return Err(ContractError::Value),
        }
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    if spec.service.as_str() != "mnq" || spec.version != ApiVersion::V1Beta1 {
        return Err(ContractError::Route);
    }
    let project = s.account().project().ok_or(ContractError::Scope)?;
    if spec.key == PROTOCOLS {
        return Ok(());
    }
    let (protocol, action) = select(spec)?;
    let target = s.path(protocol.key()).map(Part::text).transpose()?;
    if let Some(value) = target {
        id(value)?;
    }
    match action {
        Action::Get | Action::Info => return Ok(()),
        Action::List => {
            return s
                .query("project_id")
                .map(|_| ())
                .ok_or(ContractError::Scope);
        }
        _ => {}
    }
    let Approval::Messaging(account, area, product, review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    if project != account || area != region(s)? || product != protocol {
        return Err(ContractError::Scope);
    }
    if let Some(name) = s.get("name") {
        let v = name.text()?;
        if v.len() > 255 || v.trim().is_empty() || v.contains(char::is_control) {
            return Err(ContractError::Value);
        }
    }
    match (action, review) {
        (Action::Activate, MessagingReview::Activate)
        | (Action::Deactivate, MessagingReview::Deactivate) => Ok(()),
        (Action::Create, MessagingReview::Issue(bits)) => permissions(s, bits, true),
        (
            Action::Update,
            MessagingReview::Change {
                id,
                permissions: bits,
            },
        ) if target == Some(id) => permissions(s, bits, false),
        (Action::Revoke, MessagingReview::Revoke(id)) if target == Some(id) => Ok(()),
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    if spec.key == PROTOCOLS {
        return result::protocols(s, data);
    }
    let (protocol, action) = select(spec)?;
    match action {
        Action::Info | Action::Activate | Action::Deactivate => {
            result::info(s, data, protocol, action)
        }
        Action::List => result::list(s, data, protocol),
        Action::Get | Action::Update | Action::Create => {
            result::credential(s, data, protocol, action)
        }
        Action::Revoke => Err(ContractError::Value), // Only an empty 204 is defined.
    }
}
