use super::schema::{Location, Spec};
use super::*;
use crate::identity::{AccountScope, ProjectId};

mod account;
mod acl;
#[path = "intent/inference.rs"]
pub mod dedicated_ai;
mod qaas;
pub use qaas::{QaasBooking, QaasChange, QaasDimensions, QaasEvidence, QaasReview};
mod audit;
pub mod vault;
pub use audit::{AuditChange, AuditReview};
mod mailbox;
pub mod monitoring;
pub use mailbox::{MailboxChange, MailboxReview, MailboxRouting, MailboxTerm};
mod dns;
pub mod email;
pub mod hosting;
pub use dns::{DnsChange, DnsEvidence, DnsOffer, DnsReview};
mod iot;
pub use iot::review as iot_review;
mod mnq;
pub mod rabbitmq;
pub use mnq::{MessagingPermissions, MessagingProtocol, MessagingReview};
pub mod analytics;
pub mod opensearch;
mod sql;
pub mod streams;
pub use sql::SqlReview;
mod mongodb;
pub use mongodb::{MongoDbChange, MongoDbReview};
mod redis;
pub use redis::{RedisEffect, RedisReview};
mod kube;
mod rdb;
pub use rdb::{RdbChange, RdbEvidence, RdbReview};
pub mod serverless;
pub use kube::{KubeAcl, KubePool, KubeReview, KubeState};
mod apple;
pub use apple::{AppleCommitment, AppleEffect, AppleLease, ApplePrice, AppleReview};
mod dedicated;
pub use dedicated::{DedicatedAccess, DedicatedChange, DedicatedDisk, DedicatedReview};
mod edge;
mod lb;
pub mod metal;
pub use edge::*;
pub use lb::{LbChange, LbReview, LbRoutes};
mod interlink;
pub use interlink::InterlinkReview;
mod gateways;
pub use gateways::GatewayReview;
pub mod images;
mod storage;
mod vpc;
pub use storage::{StorageChange, StorageReview, StorageState};
pub use vpc::VpcChange;
mod commercial;
mod compute;
pub use compute::{ComputeEffect, ComputeIntent, ServerPower};
mod iam;
mod iam_security;
pub use iam::{IamChange, IamPrincipal, SshAlgorithm, SshPublicKey};
pub use iam_security::{
    IamSecurity, KeyLifetime, LoginMethod, PolicyPrincipal, PolicyRule, RuleScope,
};

// The same source-ledger owner selects both validators. Never silently
// fall back to generic shape checks for newly admitted operations.
macro_rules! contracts {
    ($($owner:pat => $module:ident),+ $(,)?) => {
        fn request(s: Subject<'_>, spec: &Spec) -> Result<()> {
            match spec.owner {
                $($owner => $module::request(s, spec, s.intent),)+
                _ => Err(ContractError::Route),
            }
        }

        fn response(s: Subject<'_>, spec: &Spec, data: &Value) -> Result<()> {
            match spec.owner {
                $($owner => $module::response(s, spec, data),)+
                _ => Err(ContractError::Route),
            }
        }
    };
}

contracts! {
    14 => account,
    15 => iam,
    16 => iam_security,
    17 => commercial,
    18..=20 => compute,
    21..=22 => storage,
    28 => images,
    30..=31 => vpc,
    32 => gateways,
    33 => interlink,
    34 => edge,
    35..=36 => lb,
    37..=38 => metal,
    39..=40 => dedicated,
    41 => apple,
    42 => kube,
    43..=45 => serverless,
    46..=47 => rdb,
    48 => redis,
    49 => mongodb,
    50 => sql,
    51 => opensearch,
    52 => streams,
    53 => analytics,
    54 => mnq,
    57 => rabbitmq,
    58 => iot,
    59 => dns,
    60..=61 => hosting,
    62 => email,
    63 => mailbox,
    64 => monitoring,
    67 => audit,
    68..=69 => vault,
    70 => qaas,
    71 => dedicated_ai,
}

/// Independent deletion evidence, not inferred from the operation being authorized.
///
/// Only supply this after a fresh read and a separate check that the project is
/// active, unprotected and not the default. Neither variant accepts the default
/// organization project. An ordinary removal does not grant cascading authority.
#[derive(Clone, Copy)]
pub enum ProjectRemoval<'a> {
    /// Confirmed empty. No child resources may be deleted.
    Empty(ProjectId<'a>),
    /// Destruction of the reviewed project and **all** its resources.
    WithResources {
        /// Independently reviewed project.
        id: ProjectId<'a>,
        /// Exact name from the independent observation.
        name: &'a str,
    },
}

/// Extra operation-specific acknowledgements. None grants transport authority.
///
/// Scope, account permissions, cost and destructive approval, permit validity
/// and remote-state checks remain independent of these acknowledgements.
/// Reviewing a different operation replaces the previous product decision.
#[derive(Default, Clone, Copy)]
#[must_use]
pub struct Intent<'a> {
    experimental: bool,
    sensitive: bool,
    approval: Approval<'a>,
}

#[derive(Default, Clone, Copy)]
enum Approval<'a> {
    #[default]
    None,
    Contract,
    Inference(&'a dedicated_ai::InferenceReview<'a>),
    Qaas(&'a QaasReview<'a>),
    Vault(vault::Review<'a>),
    Audit(&'a AuditReview<'a>),
    Monitoring(&'a monitoring::Review<'a>),
    Mailbox(&'a MailboxReview<'a>),
    Email(&'a email::EmailReview<'a>),
    Hosting(&'a hosting::HostingReview<'a>),
    Dns(&'a DnsReview<'a>),
    Iot(&'a iot_review::Review<'a>),
    RabbitMq(&'a rabbitmq::RabbitMqReview<'a>),
    Messaging(
        ProjectId<'a>,
        crate::identity::Region,
        MessagingProtocol,
        MessagingReview<'a>,
    ),
    Analytics(analytics::Review<'a>),
    Streams(&'a streams::StreamReview<'a>),
    OpenSearch(&'a opensearch::OpenSearchReview<'a>),
    Sql(SqlReview<'a>),
    MongoDb(&'a MongoDbReview<'a>),
    Redis(&'a RedisReview<'a>),
    Rdb(&'a RdbReview<'a>),
    Serverless(serverless::ServerlessReview<'a>),
    Kube(&'a KubeReview<'a>),
    Apple(&'a AppleReview<'a>),
    Dedicated(&'a DedicatedReview<'a>),
    Metal(&'a metal::MetalReview<'a>),
    Lb(lb::LbReview<'a>),
    Edge(EdgeReview<'a>),
    Interlink(&'a InterlinkReview<'a>),
    Gateways(GatewayReview<'a>),
    Vpc(vpc::Review<'a>),
    Images(images::RegistryReview<'a>),
    Storage(&'a StorageReview<'a>),
    Removal(ProjectRemoval<'a>),
    Iam(crate::identity::OrganizationId<'a>, IamChange<'a>),
    IamSecurity(crate::identity::OrganizationId<'a>, IamSecurity<'a>, bool),
    Commercial(commercial::Commercial<'a>),
    Compute(&'a ComputeIntent<'a>),
}

impl<'a> Intent<'a> {
    /// Enable one SDK-backed experimental operation in a reviewed integration.
    pub const fn experimental(mut self) -> Self {
        self.experimental = true;
        self
    }
    /// Permit retrieval or handling of protected output or a one-time credential.
    pub const fn sensitive(mut self) -> Self {
        self.sensitive = true;
        self
    }
    /// Confirm the exact organization and applicable terms were independently reviewed.
    pub const fn accept_contract(mut self) -> Self {
        self.approval = Approval::Contract;
        self
    }
    /// Confirm the scope of a single project removal.
    pub const fn remove_project(mut self, evidence: ProjectRemoval<'a>) -> Self {
        self.approval = Approval::Removal(evidence);
        self
    }
}

#[derive(Clone, Copy)]
pub(super) struct Subject<'a> {
    pub destination: Destination<'a>,
    pub fields: &'a [Assigned<'a>],
    pub intent: Intent<'a>,
}

impl<'a> Subject<'a> {
    pub fn account(self) -> AccountScope<'a> {
        self.destination.account()
    }

    pub fn get(self, name: &str) -> Option<&'a Part<'a>> {
        self.fields
            .iter()
            .find(|f| f.field.name == name)
            .map(|p| &p.part)
    }

    pub fn path(self, name: &str) -> Option<&'a Part<'a>> {
        input::find(self.fields, Location::Path, name)
    }

    pub fn query(self, name: &str) -> Option<&'a Part<'a>> {
        input::find(self.fields, Location::Query, name)
    }

    pub fn check(self, spec: &Spec) -> Result<()> {
        let intent = self.intent;
        if spec.experimental && !intent.experimental || spec.sensitive_read && !intent.sensitive {
            return Err(ContractError::Intent);
        }
        let org = self.account().organization().map(|id| id.as_str());
        let project = self.account().project().map(ProjectId::as_str);
        for pair in self.fields {
            let expected = match pair.field.name {
                "organization_id" | "organization" => org,
                "project_id" | "project" => project,
                _ => continue,
            };
            if expected.is_none() || Some(pair.part.text()?) != expected {
                return Err(ContractError::Scope);
            }
        }
        if let Some(Part::Array(ids)) = self.get("project_ids") {
            for id in ids {
                if project.is_some() && Some(id.text()?) != project {
                    return Err(ContractError::Scope);
                }
            }
        }
        if let Some(pages) = spec.pages {
            if let Some(size) = self.query("page_size").or_else(|| self.query("per_page"))
                && !(1..=i128::from(pages.maximum)).contains(&size.integer()?)
            {
                return Err(ContractError::Limit);
            }
            if let Some(page) = self.query("page")
                && page.integer()? < 1
            {
                return Err(ContractError::Value);
            }
        }
        request(self, spec)
    }

    pub fn check_result(self, spec: &Spec, data: &Value) -> Result<()> {
        check_account(self.account(), data)?;
        response(self, spec, data)
    }
}

fn check_account(scope: AccountScope<'_>, data: &Value) -> Result<()> {
    for (field, expected) in [
        (
            "organization_id",
            scope.organization().map(|id| id.as_str()),
        ),
        ("project_id", scope.project().map(ProjectId::as_str)),
    ] {
        if let (Some(expected), Some(value)) = (expected, data.get(field)?) {
            equal(value, expected)?;
        }
    }
    Ok(())
}

fn equal(value: &Value, expected: &str) -> Result<()> {
    if !value.with_text(|s| s == expected)? {
        return Err(ContractError::Scope);
    }
    Ok(())
}

fn echo(value: &Value, part: &Part<'_>) -> Result<()> {
    let ok = match part {
        Part::Text(s) => value.with_text(|v| v == *s)?,
        Part::Signed(n) => validation::signed(value)? == *n,
        Part::Unsigned(n) => validation::unsigned(value)? == *n,
        _ => false,
    };
    if !ok {
        return Err(ContractError::Scope);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::account::v3::project::ListProjects;
    use crate::identity::OrganizationId;
    use schema::Source;

    #[test]
    fn registry_service_and_track_must_match_the_owner() -> Result<()> {
        let subject = Subject {
            destination: Destination::control(
                ListProjects::SPEC.route(Locality::Global)?,
                AccountScope::Organization(
                    OrganizationId::new("22222222-2222-4222-8222-222222222222")
                        .map_err(|_| ContractError::Value)?,
                ),
            )
            .map_err(|_| ContractError::Route)?,
            fields: &[],
            intent: Intent::default().experimental(),
        };
        let mut wrong_service = ListProjects::SPEC;
        wrong_service.owner = 28;
        let mut wrong_track = registry::v1::api::ListNamespaces::SPEC;
        wrong_track.version = ApiVersion::V1Alpha1;
        let data = crate::wire::json::decode(b"{}", 10)?;
        for spec in [wrong_service, wrong_track] {
            assert_eq!(request(subject, &spec), Err(ContractError::Route));
            assert_eq!(response(subject, &spec, &data), Err(ContractError::Route));
        }
        Ok(())
    }

    #[test]
    fn unknown_ledger_owner_cannot_use_shape_only_validation() -> Result<()> {
        let account = AccountScope::Organization(
            OrganizationId::new("22222222-2222-4222-8222-222222222222")
                .map_err(|_| ContractError::Value)?,
        );
        let mut spec = ListProjects::SPEC;
        spec.owner = 0;
        let subject = Subject {
            destination: Destination::control(spec.route(Locality::Global)?, account)
                .map_err(|_| ContractError::Route)?,
            fields: &[],
            intent: Intent::default(),
        };
        assert_eq!(request(subject, &spec), Err(ContractError::Route));
        assert_eq!(
            response(subject, &spec, &crate::wire::json::decode(b"{}", 10)?),
            Err(ContractError::Route)
        );
        Ok(())
    }
}
