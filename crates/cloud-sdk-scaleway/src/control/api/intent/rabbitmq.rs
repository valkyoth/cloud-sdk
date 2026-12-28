//! Regional Cloud Essentials for RabbitMQ control (`messageq/v1alpha1`).
//!
//! Approve a specific scope and action. Never forward a control credential to
//! an observed endpoint. AMQP and the broker dashboard are external.
//!
//! ```
//! use cloud_sdk_scaleway::control::{
//!     Intent, rabbitmq::RabbitMqReview, messageq::v1alpha1::api::ListDeployments,
//! };
//! use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Region};
//!
//! let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
//! let review = RabbitMqReview::for_operation::<ListDeployments>(
//!     AccountScope::Project(project), Region::FrPar, None);
//! let intent = Intent::default().rabbitmq(&review);
//! let request = ListDeployments::request()?.with(ListDeployments::PROJECT_ID, project.as_str())?;
//! # let _ = (request, intent);
//! # Ok::<(), Box<dyn core::error::Error>>(())
//! ```

use super::*;
use crate::identity::{Region, ResourceId, Srn};
use crate::wire::{json::Kind as Json, scalar::Timestamp};
use RabbitMqChange as Change;
use messageq::v1alpha1::api as mq;

mod capacity;
mod credentials;
mod endpoint;
mod request;
mod response;
mod review;

pub use credentials::with_password;
pub use endpoint::RabbitMqService;
pub use review::*;

fn binding<'a>(s: Subject<'_>, spec: &Spec, intent: Intent<'a>) -> Result<&'a RabbitMqReview<'a>> {
    if spec.owner != 57
        || spec.service.as_str() != "messageq"
        || spec.version != ApiVersion::V1Alpha1
        || s.destination.locality() != Locality::Regional(Region::FrPar)
    {
        return Err(ContractError::Route);
    }
    let needs_id = match spec.key {
        mq::ListDeployments::ID
        | mq::ListVersions::ID
        | mq::ListNodeTypes::ID
        | mq::CreateDeployment::ID => false,
        mq::GetDeployment::ID
        | mq::UpdateDeployment::ID
        | mq::UpgradeDeployment::ID
        | mq::DeleteDeployment::ID
        | mq::DownloadDeploymentCertificateAuthority::ID
        | mq::ListUsers::ID
        | mq::CreateUser::ID
        | mq::UpdateUser::ID
        | mq::DeleteUser::ID
        | mq::CreateEndpoint::ID
        | mq::DeleteEndpoint::ID => true,
        _ => return Err(ContractError::Route),
    };
    let Approval::RabbitMq(review) = intent.approval else {
        return Err(ContractError::Intent);
    };
    confirm(review.operation == spec.key)?;
    if review.account != Some(s.account())
        || review.region != Some(Region::FrPar)
        || review.deployment.is_some() != needs_id
    {
        return Err(ContractError::Scope);
    }
    if let Some(id) = review.deployment {
        uuid(id)?;
        if spec.key != mq::DeleteEndpoint::ID && required(s, "deployment_id")? != id {
            return Err(ContractError::Scope);
        }
    }
    if !matches!(
        spec.key,
        mq::ListNodeTypes::ID | mq::ListVersions::ID | mq::ListDeployments::ID
    ) && s.account().project().is_none()
    {
        return Err(ContractError::Scope);
    }
    Ok(review)
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    request::check(s, spec.key, binding(s, spec, intent)?)
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    response::check(s, spec.key, data, binding(s, spec, s.intent)?)
}

fn required<'a>(s: Subject<'a>, key: &str) -> Result<&'a str> {
    s.get(key).ok_or(ContractError::Missing)?.text()
}

fn object<'a>(s: Subject<'a>, part: &'a Part<'a>) -> Result<Subject<'a>> {
    let Part::Object(fields) = part else {
        return Err(ContractError::Value);
    };
    Ok(Subject { fields, ..s })
}

fn uuid(id: &str) -> Result<()> {
    ResourceId::new(id)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

fn label(value: &str, maximum: usize) -> Result<()> {
    if value.len() > maximum {
        return Err(ContractError::Limit);
    }
    if value.trim().is_empty() || value.contains(char::is_control) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn identifier(value: &str, extra: u8) -> Result<()> {
    label(value, 128)?;
    if !value
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-') || b == extra)
    {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn username(value: &str) -> Result<()> {
    identifier(value, b'$')
}

fn name(value: &str) -> Result<()> {
    identifier(value, b'-')
}

fn tag(value: &str) -> Result<()> {
    identifier(value, b'=')
}

fn confirm(ok: bool) -> Result<()> {
    if !ok {
        return Err(ContractError::Intent);
    }
    Ok(())
}

fn expect(value: Presence<Observed<'_>>, expected: &str) -> Result<()> {
    if !value.required()?.inspect(|v| v == expected)? {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn same(a: &Value, b: &Value) -> Result<bool> {
    Ok(a.with_text(|name| b.with_text(|v| v == name))??)
}

fn distinct(items: &[Value], key: &str, max: usize) -> Result<()> {
    if items.len() > max {
        return Err(ContractError::Limit);
    }
    for (index, item) in items.iter().enumerate() {
        let id = item.required(key)?;
        id.with_text(|v| label(v, 128))??;
        for other in items.iter().take(index) {
            if same(id, other.required(key)?)? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

fn provenance(
    s: Subject<'_>,
    item: &Value,
    kind: &str,
    key: &str,
    parent: Option<&str>,
) -> Result<()> {
    check_account(s.account(), item)?;
    equal(item.required("region")?, Region::FrPar.as_str())?;
    if let Some(value) = item.get("srn")? {
        value.with_text(|v| {
            let srn = Srn::parse(v).map_err(|_| ContractError::Value)?;
            srn.verify_scope(
                cloud_sdk::service_id!("messageq"),
                s.destination.locality(),
                parent.map(|id| ("deployments", id)),
                kind,
            )
            .map_err(|_| ContractError::Scope)?;
            equal(item.required(key)?, srn.resource_id())
        })??;
    }
    Ok(())
}
