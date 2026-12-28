//! Public API proofs for the six schema-required nullable inputs. Preparation
//! only: no permit, authorization, credentials, I/O or transport exchanges.
#![cfg(feature = "control")]
#![forbid(unsafe_code)]

use cloud_sdk::{Method, operation::CurrencyCode};
use cloud_sdk_scaleway::{
    control::{
        AuditChange, AuditReview, ContractError, ControlClient, DnsChange, DnsEvidence, DnsReview,
        Intent, Operation, QaasChange, QaasDimensions, QaasEvidence, QaasReview, VpcChange,
        baremetal::v1::api as bm,
        domain::v2beta1::api::UpdateDNSZone,
        environmental_footprint::v1alpha1::user::DownloadImpactReport,
        execute::PlanCost,
        metal::{MetalChange, MetalOrder, MetalReview},
        qaas::v1alpha1::api::CreateProcess,
        vpc::v2::api::{AclRuleInput, AclRuleInputFields, SetAcl},
    },
    endpoint::Destination,
    identity::{AccountScope, Locality, OrganizationId, ProjectId, Region, ResourceId, Zone},
};
use cloud_sdk_testkit::MockTransport;

type Check<T = ()> = Result<T, Box<dyn core::error::Error>>;
const ORG: &str = "11111111-1111-4111-8111-111111111111";
const PROJECT: &str = "22222222-2222-4222-8222-222222222222";
const RESOURCE: &str = "33333333-3333-4333-8333-333333333333";
const OTHER: &str = "44444444-4444-4444-8444-444444444444";

fn project() -> Check<AccountScope<'static>> {
    Ok(AccountScope::OrganizationProject {
        organization: OrganizationId::new(ORG)?,
        project: ProjectId::new(PROJECT)?,
    })
}

fn client<O: Operation>(
    account: AccountScope<'static>,
    locality: Locality,
) -> Check<ControlClient<'static, MockTransport<'static>>> {
    let route = O::route(locality)?;
    let endpoint = Destination::control(route, account)?;
    let mock = MockTransport::new(&[]).with_endpoint(endpoint.identity());
    Ok(ControlClient::with_trusted_transport(route, account, mock)?)
}

#[test]
fn acl_explicit_null_and_text_are_different_complete_approved_records() -> Check {
    assert!(AclRuleInput::DESCRIPTION.nullable());
    let account = project()?;
    let client = client::<SetAcl>(account, Locality::Regional(Region::FrPar))?;
    let null =
        AclRuleInput::without_description("ANY", "::/0", (0, 0), "fd00::/64", (0, 0), "drop")?;
    let text = AclRuleInput::object(AclRuleInputFields {
        protocol: "ANY",
        source: "::/0",
        src_port_low: 0,
        src_port_high: 0,
        destination: "fd00::/64",
        dst_port_low: 0,
        dst_port_high: 0,
        action: "drop",
        description: "private",
    })?;
    let null_rules = [&null];
    let text_rules = [&text];
    let no_text = SetAcl::request(RESOURCE, &null_rules, true, "accept")?;
    let labeled = SetAcl::request(RESOURCE, &text_rules, true, "accept")?;
    for (record, other, description) in [
        (&no_text, &labeled, "null"),
        (&labeled, &no_text, r#""private""#),
    ] {
        let intent = Intent::default().sensitive().vpc_change(
            account,
            Region::FrPar,
            VpcChange::ReplaceAcl(record, true, false),
        );
        assert_eq!(
            client.prepare(other, intent).err(),
            Some(ContractError::Intent)
        );
        let body = format!(
            r#"{{"rules":[{{"protocol":"ANY","source":"::/0","src_port_low":0,"src_port_high":0,"destination":"fd00::/64","dst_port_low":0,"dst_port_high":0,"action":"drop","description":{description}}}],"is_ipv6":true,"default_policy":"accept"}}"#
        );
        client
            .prepare(record, intent)?
            .inspect(|method, path, data| {
                assert_eq!(method, Method::Put);
                assert_eq!(
                    path,
                    format!("/vpc/v2/regions/fr-par/vpcs/{RESOURCE}/acl-rules")
                );
                assert_eq!(data, Some(body.as_bytes()));
            })?;
    }
    assert_eq!(
        null.with(AclRuleInput::DESCRIPTION, "second").err(),
        Some(ContractError::Duplicate)
    );
    assert_eq!(
        text.with_null(AclRuleInput::DESCRIPTION).err(),
        Some(ContractError::Duplicate)
    );
    Ok(())
}

#[test]
fn metal_zone_is_a_closed_enum_and_must_also_match_the_route() -> Check {
    use bm::{
        BatchCreateServers as Batch, BatchCreateServersRequestServerConfig as Config,
        CreateServerRequest as Common,
    };
    assert!(Common::ZONE.nullable());
    let zones = [
        "fr-par-1", "fr-par-2", "nl-ams-1", "nl-ams-2", "pl-waw-2", "pl-waw-3",
    ];
    assert_eq!(Common::ZONE.choices(), zones);
    let account = project()?;
    let client = client::<Batch>(account, Locality::Zonal(Zone::FrPar1))?;
    let order = MetalOrder {
        name: "node",
        offer_id: RESOURCE,
        options: &[],
        period: None,
        available: 1,
        batch: &["web-1"],
        protected: false,
        installation: None,
        user_data: false,
    };
    let review = MetalReview::for_operation::<Batch>(account, Zone::FrPar1, &[])
        .change(MetalChange::Order(&order));
    let intent = Intent::default().metal(&review).sensitive();
    let server = Config::object()?.with(Config::HOSTNAME, "web-1")?;
    let servers = [&server];
    for zone in zones.into_iter().chain(["", "null", "unknown"]) {
        let config =
            Common::object(zone, RESOURCE, "node", "lab")?.with(Common::PROJECT_ID, PROJECT)?;
        let request = Batch::request(&config, &servers)?;
        let prepared = client.prepare(&request, intent);
        if zone == "fr-par-1" {
            let body = format!(
                r#"{{"common_configuration":{{"zone":"fr-par-1","offer_id":"{RESOURCE}","project_id":"{PROJECT}","name":"node","description":"lab"}},"servers":[{{"hostname":"web-1"}}]}}"#
            );
            prepared?.inspect(|method, path, data| {
                assert_eq!(method, Method::Post);
                assert_eq!(path, "/baremetal/v1/zones/fr-par-1/batch-create-servers");
                assert_eq!(data, Some(body.as_bytes()));
            })?;
        } else if zones.contains(&zone) {
            assert_eq!(prepared.err(), Some(ContractError::Scope));
        } else {
            assert_eq!(prepared.err(), Some(ContractError::Value));
        }
    }
    let config = Common::object("fr-par-1", RESOURCE, "node", "lab")?;
    assert_eq!(
        config.with_null(Common::ZONE).err(),
        Some(ContractError::Duplicate)
    );
    Ok(())
}

#[test]
fn report_requires_the_concrete_reviewed_date() -> Check {
    type Download = DownloadImpactReport;
    let org = OrganizationId::new(ORG)?;
    let client = client::<Download>(AccountScope::Organization(org), Locality::Global)?;
    let date = "2026-01-01T00:00:00Z";
    let review =
        AuditReview::new::<Download>(org, Locality::Global, AuditChange::Report(date, "monthly"))?;
    let intent = Intent::default().sensitive().audit(&review);
    let request = Download::request(ORG, date, "monthly")?;
    let body = format!(r#"{{"organization_id":"{ORG}","date":"{date}","type":"monthly"}}"#);
    client
        .prepare(&request, intent)?
        .inspect(|method, path, data| {
            assert_eq!(method, Method::Post);
            assert_eq!(path, "/environmental-footprint/v1alpha1/reports/download");
            assert_eq!(data, Some(body.as_bytes()));
        })?;
    assert!(Download::DATE.nullable());
    assert_eq!(
        request.with_null(Download::DATE).err(),
        Some(ContractError::Duplicate)
    );
    for (value, error) in [
        ("", ContractError::Value),
        ("null", ContractError::Value),
        ("2026-02-01T00:00:00Z", ContractError::Intent),
    ] {
        let candidate = Download::request(ORG, value, "monthly")?;
        assert_eq!(client.prepare(&candidate, intent).err(), Some(error));
    }
    Ok(())
}

#[test]
fn dns_binds_an_explicit_destination_without_changing_projects() -> Check {
    type Rename = UpdateDNSZone;
    let account = project()?;
    let client = client::<Rename>(account, Locality::Global)?;
    let current = "example.test";
    let new = "dev.example.test";
    let evidence = DnsEvidence::Zone {
        zone: current,
        scaleway_ns: true,
    };
    for (name, project_id, error) in [
        ("", PROJECT, ContractError::Missing),
        ("bad..name", PROJECT, ContractError::Value),
        (new, OTHER, ContractError::Scope),
    ] {
        let request = Rename::request(current, name, project_id)?;
        let review = DnsReview::new(account, DnsChange::Rename, &request).evidence(evidence);
        let intent = Intent::default().sensitive().review_dns(&review);
        assert_eq!(client.prepare(&request, intent).err(), Some(error));
    }

    assert!(Rename::NEW_DNS_ZONE.nullable());
    let request = Rename::request(current, new, PROJECT)?;
    let review = DnsReview::new(account, DnsChange::Rename, &request).evidence(evidence);
    let intent = Intent::default().sensitive().review_dns(&review);
    let body = format!(r#"{{"new_dns_zone":"{new}","project_id":"{PROJECT}"}}"#);
    client
        .prepare(&request, intent)?
        .inspect(|method, path, data| {
            assert_eq!(method, Method::Patch);
            assert_eq!(path, "/domain/v2beta1/dns-zones/example.test");
            assert_eq!(data, Some(body.as_bytes()));
        })?;
    let other = Rename::request(current, "other.example.test", PROJECT)?;
    assert_eq!(
        client.prepare(&other, intent).err(),
        Some(ContractError::Intent)
    );
    assert_eq!(
        request.with_null(Rename::NEW_DNS_ZONE).err(),
        Some(ContractError::Duplicate)
    );
    Ok(())
}

#[test]
fn process_binds_both_concrete_identities_independently() -> Check {
    let account = project()?;
    let client = client::<CreateProcess>(account, Locality::Global)?;
    let capacity = QaasDimensions {
        qubits: 1,
        shots: 1,
        circuits: 1,
    };
    let price = PlanCost::new(CurrencyCode::new("EUR")?, 2, 100, 120)?;
    let request = CreateProcess::request(PROJECT, RESOURCE, OTHER, "demo")?;
    let proof = QaasReview::new(account, QaasChange::CreateProcess, &request)
        .state("available")
        .capacity(ResourceId::new(RESOURCE)?, capacity, capacity)
        .priced(price);
    let intent = Intent::default().sensitive();
    assert_eq!(
        client.prepare(&request, intent.review_qaas(&proof)).err(),
        Some(ContractError::Intent)
    );
    for (platform, application, valid) in [
        (RESOURCE, OTHER, true),
        (PROJECT, OTHER, false),
        (RESOURCE, PROJECT, false),
        (OTHER, RESOURCE, false),
    ] {
        let review = proof.evidence(QaasEvidence::Compatibility {
            platform: ResourceId::new(platform)?,
            application: ResourceId::new(application)?,
        });
        let prepared = client.prepare(&request, intent.review_qaas(&review));
        if !valid {
            assert_eq!(prepared.err(), Some(ContractError::Scope));
            continue;
        }
        let body = format!(
            r#"{{"project_id":"{PROJECT}","platform_id":"{RESOURCE}","application_id":"{OTHER}","name":"demo"}}"#
        );
        prepared?.inspect(|method, path, data| {
            assert_eq!(method, Method::Post);
            assert_eq!(path, "/qaas/v1alpha1/processes");
            assert_eq!(data, Some(body.as_bytes()));
        })?;
    }
    for field in [CreateProcess::PLATFORM_ID, CreateProcess::APPLICATION_ID] {
        assert!(field.nullable());
        assert_eq!(
            CreateProcess::request(PROJECT, RESOURCE, OTHER, "demo")?
                .with_null(field)
                .err(),
            Some(ContractError::Duplicate)
        );
    }
    Ok(())
}
