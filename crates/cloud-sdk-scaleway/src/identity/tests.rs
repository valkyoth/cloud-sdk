use cloud_sdk::service_id;

use super::*;

const ID: &str = "25f6c309-a2c6-4fb2-8d16-57960c3fb9df";

#[test]
fn roles_are_not_interchangeable() -> Result<(), IdentityError> {
    let project = ProjectId::new(ID)?;
    let organization = OrganizationId::new(ID)?;
    let both = AccountScope::OrganizationProject {
        project,
        organization,
    };
    assert_eq!(both.organization(), Some(organization));
    assert_eq!(both.project(), Some(project));
    assert_ne!(
        AccountScope::Project(project),
        AccountScope::Organization(organization)
    );
    assert_eq!(AccountScope::Unscoped.project(), None);
    assert_eq!(AccountScope::Unscoped.organization(), None);
    assert_eq!(ResourceId::new(ID)?.as_str(), ID);
    assert_eq!(Scaleway::ID.as_str(), "scaleway");
    Ok(())
}

#[test]
fn malformed_uuid_cannot_be_a_path_component() {
    for value in [
        "",
        "00000000-0000-0000-0000-000000000000",
        "25F6c309-a2c6-4fb2-8d16-57960c3fb9df",
        "25f6c309-a2c6-4fb2-8d16-57960c3fb9dg",
        "25f6c309a2c64fb28d1657960c3fb9df",
        "25f6c309-a2c6-4fb2-8d16-57960c3fb9d",
        "25f6c309-a2c6-4fb2-8d16-57960c3fb9df/",
        "25f6c309-a2c6-4fb2-8d16-57960c3fb9df\n",
        "25f6c309%2fc6-4fb2-8d16-57960c3fb9df",
        "25f6c309-a2c6-4fb2/8d16-57960c3fb9df",
    ] {
        assert_eq!(ProjectId::new(value), Err(IdentityError::InvalidId));
        assert_eq!(OrganizationId::new(value), Err(IdentityError::InvalidId));
        assert_eq!(ResourceId::new(value), Err(IdentityError::InvalidId));
    }
}

#[test]
fn path_segments_and_bucket_labels_are_distinct() {
    for segment in [
        "", ".", "..", ".%2E", "x/y", "x\\y", "x%252Fy", "x?y", "x#y", "x\r", "x y", "x:y", "x@y",
        "\u{ff0f}",
    ] {
        assert!(ResourceName::new(segment).is_err());
    }
    assert!(ResourceName::new("one_A.0~-").is_ok());
    for name in [
        "ab",
        "bad.",
        ".bad",
        "-bad",
        "bad-",
        "a..b",
        "a.-b",
        "a-.b",
        "xn--test",
        "A-b",
        "a_b",
        "127.0.0.1",
        "127.01.01.01",
        "bad/name",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ] {
        assert!(BucketName::new(name).is_err());
    }
    assert!(BucketName::new("logs.2026").is_ok());
    assert!(
        BucketName::new("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").is_ok()
    );
}

#[test]
fn wire_codes_are_closed_and_round_trip() -> Result<(), IdentityError> {
    for zone in [
        "fr-par-1", "fr-par-2", "fr-par-3", "nl-ams-1", "nl-ams-2", "nl-ams-3", "pl-waw-1",
        "pl-waw-2", "pl-waw-3", "it-mil-1", "it-mil-2", "it-mil-3",
    ] {
        let parsed = Zone::parse(zone)?;
        assert_eq!(parsed.as_str(), zone);
        assert!(zone.starts_with(parsed.region().as_str()));
        assert_eq!(Region::parse(parsed.region().as_str())?, parsed.region());
        assert!(!LocalityPolicy::Regions(&[parsed.region()]).admits(Locality::Zonal(parsed)));
        assert!(!LocalityPolicy::Zones(&[]).admits(Locality::Zonal(parsed)));
    }
    for value in [
        "",
        "FR-PAR",
        "fr-par-01",
        "fr-par-4",
        "eu-west",
        "fr-par%2F",
        "fr-par\n",
    ] {
        assert!(Region::parse(value).is_err());
        assert!(Zone::parse(value).is_err());
    }
    for version in [
        "v1", "v2", "v3", "v1alpha1", "v1alpha2", "v2alpha1", "v1beta1", "v2beta1",
    ] {
        let parsed = ApiVersion::parse(version)?;
        assert_eq!(parsed.as_str(), version);
        assert_eq!(parsed.track() == ReleaseTrack::Stable, version.len() == 2);
    }
    for invalid in ["v01", "v4", "v2Alpha1", "v2beta", "v1/", "latest"] {
        assert_eq!(
            ApiVersion::parse(invalid),
            Err(IdentityError::UnknownVersion)
        );
    }
    Ok(())
}

#[test]
fn contract_signature_has_its_own_global_account_identity() -> Result<(), IdentityError> {
    let value = "srn://account.scw.eu/contract-signatures/25f6c309-a2c6-4fb2-8d16-57960c3fb9df";
    let name = Srn::parse(value)?;
    name.verify_scope(
        service_id!("account"),
        Locality::Global,
        None,
        "contract-signatures",
    )?;
    assert_eq!(name.resource_id(), ID);
    for rejected in [
        "srn://account.invalid/contract-signatures/25f6c309-a2c6-4fb2-8d16-57960c3fb9df",
        "srn://account.scw.eu/regions/fr-par/contract-signatures/25f6c309-a2c6-4fb2-8d16-57960c3fb9df",
        "srn://account.scw.eu/contract-signature/25f6c309-a2c6-4fb2-8d16-57960c3fb9df",
    ] {
        assert!(Srn::parse(rejected).is_err());
    }
    Ok(())
}

#[test]
fn srns_retain_partition_locality_parents_and_aliases() -> Result<(), IdentityError> {
    let secret = Srn::parse(
        "srn://secret-manager.scw.eu/regions/fr-par/secrets/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/versions/5",
    )?;
    assert_eq!(secret.partition().as_str(), "scw.eu");
    assert_eq!(secret.product(), "secret-manager");
    assert_eq!(secret.resource_type(), "versions");
    assert_eq!(secret.resource_id(), "5");
    let locality = Locality::Regional(Region::FrPar);
    let parent = Some(("secrets", ID));
    let service = service_id!("secret-manager");
    secret.verify_scope(service, locality, parent, "versions")?;
    for mismatch in [
        secret.verify_scope(service, Locality::Global, parent, "versions"),
        secret.verify_scope(service, locality, None, "versions"),
        secret.verify_scope(service, locality, parent, "secrets"),
        secret.verify_scope(service_id!("key-manager"), locality, parent, "versions"),
    ] {
        assert_eq!(mismatch, Err(IdentityError::SrnMismatch));
    }
    let gateway = Srn::parse(
        "srn://public-gateway.scw.eu/zones/fr-par-1/gateways/25f6c309-a2c6-4fb2-8d16-57960c3fb9df",
    )?;
    assert_eq!(gateway.service(), service_id!("vpc-gw"));
    assert_eq!(gateway.locality(), Locality::Zonal(Zone::FrPar1));
    let object = Srn::parse("srn://object.scw.eu/buckets/archive/objects/2026/12/log.json")?;
    assert_eq!(object.parent(), Some(("buckets", "archive")));
    assert_eq!(object.resource_id(), "2026/12/log.json");
    assert_eq!(object.locality(), Locality::Global);
    assert_eq!(Srn::parse(object.as_str())?, object);
    let user = Srn::parse(
        "srn://datawarehouse.scw.eu/regions/fr-par/deployments/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/users/alex",
    )?;
    assert_eq!(user.parent(), Some(("deployments", ID)));
    assert_eq!(user.resource_id(), "alex");
    Ok(())
}

#[test]
fn management_access_is_bound_to_one_zonal_metal_server() -> Result<(), IdentityError> {
    let access = Srn::parse(
        "srn://elastic-metal.scw.eu/zones/fr-par-1/servers/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/bmc-access",
    )?;
    assert_eq!(access.resource_id(), ID);
    access.verify_scope(
        service_id!("baremetal"),
        Locality::Zonal(Zone::FrPar1),
        Some(("servers", ID)),
        "bmc-access",
    )?;
    for invalid in [
        "srn://elastic-metal.scw.eu/zones/fr-par-1/offers/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/bmc-access",
        "srn://elastic-metal.scw.eu/regions/fr-par/servers/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/bmc-access",
        "srn://elastic-metal.scw.eu/zones/fr-par-1/servers/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/bmc-access/other",
    ] {
        assert!(Srn::parse(invalid).is_err());
    }
    Ok(())
}

#[test]
fn named_user_srns_preserve_dollars_only_in_supported_namespaces() -> Result<(), IdentityError> {
    let user = Srn::parse(
        "srn://searchdb.scw.eu/regions/fr-par/deployments/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/users/ops$",
    )?;
    assert_eq!(user.resource_id(), "ops$");
    let broker = Srn::parse(
        "srn://messageq.scw.eu/regions/fr-par/deployments/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/users/ops$",
    )?;
    assert_eq!(broker.resource_id(), "ops$");
    for rejected in [
        "srn://messageq.scw.eu/regions/fr-par/deployments/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/users/ops%24",
        "srn://searchdb.scw.eu/regions/fr-par/deployments/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/users/ops%24",
        "srn://searchdb.scw.eu/regions/fr-par/deployments/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/users/ops$/other",
        "srn://searchdb.scw.eu/regions/fr-par/deployments/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/users/ops$?grant",
        "srn://datawarehouse.scw.eu/regions/fr-par/deployments/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/users/ops$",
        "srn://object.scw.eu/buckets/archive/objects/ops$",
    ] {
        assert!(Srn::parse(rejected).is_err());
    }
    Ok(())
}

#[test]
fn srns_are_never_generic_urls_or_authorizations() {
    for invalid in [
        "https://object.scw.eu/buckets/archive",
        "srn://object.scw.cloud/buckets/archive",
        "srn://object.scw.eu.invalid.scw.eu/buckets/archive",
        "srn://user@object.scw.eu/buckets/archive",
        "srn://object.scw.eu:443/buckets/archive",
        "srn://unknown.scw.eu/buckets/archive",
        "srn://object.scw.eu/regions/fr-par/buckets/archive",
        "srn://object.scw.eu/buckets/archive/objects/",
        "srn://object.scw.eu/buckets/archive/objects/a//b",
        "srn://object.scw.eu/buckets/archive/objects/a/../b",
        "srn://object.scw.eu/buckets/archive/objects/a%252Fb",
        "srn://object.scw.eu/buckets/archive/objects/a#x",
        "srn://object.scw.eu/buckets/archive/objects/a?x",
        "srn://iam.scw.eu/users/not-a-uuid",
        "srn://iam.scw.eu/regions/fr-par/users/25f6c309-a2c6-4fb2-8d16-57960c3fb9df",
        "srn://iam.scw.eu/users/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/keys/id",
        "srn://instance.scw.eu/zones/fr-par-4/servers/25f6c309-a2c6-4fb2-8d16-57960c3fb9df",
        "srn://secret-manager.scw.eu/regions/fr-par/secrets/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/versions/01",
        "srn://secret-manager.scw.eu/regions/fr-par/secrets/25f6c309-a2c6-4fb2-8d16-57960c3fb9df/versions/4294967296",
    ] {
        assert!(Srn::parse(invalid).is_err());
    }
}
