//! Regional Web Hosting management. A panel session is not a control endpoint.
//!
//! ```
//! use cloud_sdk_scaleway::control::{
//!     Intent, hosting::HostingReview, webhosting::v1::hosting::GetHosting,
//! };
//! use cloud_sdk_scaleway::identity::{AccountScope, ProjectId, Region};
//!
//! let project = ProjectId::new("11111111-1111-4111-8111-111111111111")?;
//! let id = "33333333-3333-4333-8333-333333333333";
//! let review = HostingReview::for_operation::<GetHosting>(
//!     AccountScope::Project(project), Region::FrPar, Some(id));
//! let intent = Intent::default().hosting(&review).sensitive();
//! let request = GetHosting::request(id)?;
//! # let _ = (request, intent);
//! # Ok::<(), Box<dyn core::error::Error>>(())
//! ```

use super::*;
use crate::identity::{Region, ResourceId, Srn};
use crate::wire::{json::Kind as Json, scalar::Timestamp};
use HostingChange as Change;
use validation::unsigned;
use webhosting::v1::{backup as backups, hosting as api, offer as offers};

mod backup;
mod catalog;
mod panel;
mod plans;
mod response;
mod review;
mod services;
mod validation_rules;

pub use backup::HostingProgress;
pub use review::*;
pub use services::*;
use validation_rules::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Catalog,
    Inventory,
    Project,
    Lookup,
    Existing,
    Domain,
}

fn scope(s: Subject<'_>, spec: &Spec) -> Result<Scope> {
    if spec.service.as_str() != "webhosting"
        || spec.version != ApiVersion::V1
        || s.destination.service() != spec.service
    {
        return Err(ContractError::Route);
    }
    match spec.owner {
        60 => {}
        61 => return services::scope(spec.key),
        _ => return Err(ContractError::Route),
    }
    Ok(match spec.key {
        offers::ListOffers::ID if s.query("hosting_id").is_none() => Scope::Catalog,
        api::ListHostings::ID => Scope::Inventory,
        api::CreateHosting::ID => Scope::Project,
        api::GetHosting::ID => Scope::Lookup,
        offers::ListOffers::ID
        | api::GetResourceSummary::ID
        | api::UpdateHosting::ID
        | api::DeleteHosting::ID
        | api::ResetHosting::ID
        | api::ResetHostingPassword::ID
        | api::CreateSession::ID
        | api::AddCustomDomain::ID
        | api::RemoveCustomDomain::ID
        | api::UpdateHostingFreeDomain::ID
        | api::DeleteHostingDomains::ID
        | api::MigrateControlPanel::ID
        | backups::ListBackups::ID
        | backups::ListBackupItems::ID
        | backups::GetBackup::ID
        | backups::RestoreBackup::ID
        | backups::RestoreBackupItems::ID
        | backups::ListRecentProgresses::ID
        | backups::GetProgress::ID => Scope::Existing,
        _ => return Err(ContractError::Route),
    })
}

fn binding<'a>(s: Subject<'_>, spec: &Spec, intent: Intent<'a>) -> Result<&'a HostingReview<'a>> {
    let target = scope(s, spec)?;
    let Approval::Hosting(v) = intent.approval else {
        return Err(ContractError::Intent);
    };
    confirm(v.operation == spec.key)?;
    if v.account != Some(s.account()) || v.region != Some(region(s)?) {
        return Err(ContractError::Scope);
    }
    if target == Scope::Inventory {
        if s.account().project().is_some() {
            required(s, "project_id")?;
        } else if s.account().organization().is_some() {
            required(s, "organization_id")?;
        } else {
            return Err(ContractError::Scope);
        }
    } else if target != Scope::Catalog && s.account().project().is_none() {
        return Err(ContractError::Scope);
    }
    if matches!(target, Scope::Lookup | Scope::Existing | Scope::Domain) {
        let id = v.id.ok_or(ContractError::Scope)?;
        uuid(id)?;
        if target != Scope::Domain && required(s, "hosting_id")? != id {
            return Err(ContractError::Scope);
        }
    } else if v.id.is_some() {
        return Err(ContractError::Scope);
    }
    if matches!(target, Scope::Existing | Scope::Domain) {
        let plan = v.plan()?;
        expect(
            plan.get(api::Hosting::ID)?,
            v.id.ok_or(ContractError::Scope)?,
        )?;
        expect(plan.get(api::Hosting::REGION)?, region(s)?.as_str())?;
        expect(
            plan.get(api::Hosting::PROJECT_ID)?,
            s.account().project().ok_or(ContractError::Scope)?.as_str(),
        )?;
        let login = plan.get(api::Hosting::USER)?.required()?;
        expect(
            login.get(api::HostingUser::USERNAME)?,
            v.user.ok_or(ContractError::Intent)?,
        )?;
        if spec.risk != Risk::Read {
            confirm(
                plan.get(api::Hosting::STATUS)?
                    .required()?
                    .inspect(|s| s == "ready")?,
            )?;
            confirm(
                plan.get(api::Hosting::PROVIDER)?
                    .required()?
                    .inspect(|s| matches!(s, "elements" | "dedibox"))?,
            )?;
        }
    }
    Ok(v)
}

impl<'a> HostingReview<'a> {
    fn plan(&self) -> Result<&'a View<'a, api::Hosting>> {
        self.current.ok_or(ContractError::Intent)
    }
    fn unprotected(&self) -> Result<()> {
        confirm(!self.plan()?.get(api::Hosting::PROTECTED)?.required()?)
    }
}

pub(super) fn request(s: Subject<'_>, spec: &Spec, intent: Intent<'_>) -> Result<()> {
    let v = binding(s, spec, intent)?;
    if spec.owner == 61 {
        return services::request(s, spec.key, v);
    }
    if spec.key.starts_with("webhosting/v1/BackupApi/") {
        return backup::request(s, spec.key, v);
    }
    plans::check(s, spec.key, v)
}

pub(super) fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
    let v = binding(s, spec, s.intent)?;
    context(s, data)?;
    if spec.owner == 61 {
        return services::response(s, spec.key, v, data);
    }
    if spec.key.starts_with("webhosting/v1/BackupApi/") {
        return backup::response(s, spec.key, data);
    }
    response::check(s, spec.key, v, data)
}
