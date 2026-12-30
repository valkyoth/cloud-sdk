use super::*;
use EndpointSpecPrivateNetworkSpec as Private;
use EndpointSpecPrivateNetworkSpecIpamConfig as Ipam;

const IP1: &str = "10.0.0.2/24";
const IP2: &str = "10.0.0.3/24";
const IP3: &str = "10.0.0.4/24";

fn private(id: &str, mode: &str) -> String {
    format!(
        concat!(
            r#"{{"port":6379,"private_network":{{"id":"{}","service_ips":["10.0.0.2/24","10.0.0.3/24","10.0.0.4/24"],"#,
            r#""zone":"fr-par-1","provisioning_mode":"{}"}},"ips":["10.0.0.2","10.0.0.3","10.0.0.4"],"id":"{}"}}"#
        ),
        NETWORK, mode, id
    )
}

fn fixed() -> Result<Record<'static, Private>> {
    Private::object()?
        .with(Private::ID, NETWORK)?
        .with(Private::SERVICE_IPS, &[IP1, IP2, IP3])
}

fn static_body() -> String {
    format!(
        r#"{{"private_network":{{"id":"{NETWORK}","service_ips":["10.0.0.2/24","10.0.0.3/24","10.0.0.4/24"]}}}}"#
    )
}

#[test]
fn standalone_child_read_update_and_removal_return_different_types() -> Result<()> {
    let old = read(&cluster())?;
    let path = format!("{BASE}/endpoints/{ENDPOINT}");
    let evidence = RedisReview::for_cluster::<GetEndpoint>(&old);
    let response = approved(&evidence).exchange(
        GetEndpoint::request(ENDPOINT)?,
        Method::Get,
        &path,
        None,
        &public(),
    );
    assert_eq!(response.data()?.get(Endpoint::PORT)?.required()?, 6379);

    let change = RedisReview::for_cluster::<UpdateEndpoint>(&old);
    let _ = approved(&change).exchange(
        UpdateEndpoint::request(ENDPOINT)?.with(UpdateEndpoint::PRIVATE_NETWORK, &fixed()?)?,
        Method::Patch,
        &path,
        Some(&static_body()),
        &private(ENDPOINT, "static"),
    );

    let delete = RedisReview::for_cluster::<DeleteEndpoint>(&old);
    let request = DeleteEndpoint::request(ENDPOINT)?;
    approved(&delete).rejects(&request, ContractError::Intent);
    let result = approved(&delete.effects(&[Disconnect])).exchange(
        request,
        Method::Delete,
        &path,
        None,
        &cluster().replace(&public(), ""),
    );
    assert!(
        result
            .data()?
            .get(Cluster::ENDPOINTS)?
            .required()?
            .is_empty()
    );
    Ok(())
}

#[test]
fn explicit_addresses_for_add_and_ipam_for_replacement() -> Result<()> {
    let old = read(&cluster())?;
    let path = format!("{BASE}/clusters/{ID}/endpoints");
    let settings = fixed()?;
    let spec = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &settings)?;
    let evidence = RedisReview::for_cluster::<AddEndpoints>(&old);
    let _ = approved(&evidence).exchange(
        AddEndpoints::request(ID, &[&spec])?,
        Method::Post,
        &path,
        Some(&format!(r#"{{"endpoints":[{}]}}"#, static_body())),
        &format!(
            r#"{{"endpoints":[{},{}],"total_count":2}}"#,
            public(),
            private(OTHER, "static")
        ),
    );

    let ipam = Ipam::object()?;
    let managed = Private::object()?
        .with(Private::ID, NETWORK)?
        .with(Private::IPAM_CONFIG, &ipam)?;
    let endpoint = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &managed)?;
    let evidence = RedisReview::for_cluster::<SetEndpoints>(&old).effects(&[ReplaceEndpoints]);
    let _ = approved(&evidence).exchange(
        SetEndpoints::request(ID, &[&endpoint])?,
        Method::Put,
        &path,
        Some(&format!(
            r#"{{"endpoints":[{{"private_network":{{"id":"{NETWORK}","ipam_config":{{}}}}}}]}}"#
        )),
        &format!(r#"{{"endpoints":[{}]}}"#, private(OTHER, "ipam")),
    );
    Ok(())
}

#[test]
fn static_capacity_must_cover_all_nodes_including_an_expansion() -> Result<()> {
    let old = read(&cluster().replace(&public(), &private(ENDPOINT, "static")))?;
    let grow = RedisReview::for_cluster::<MigrateCluster>(&old).effects(&[ScaleWithoutRenewal]);
    approved(&grow).rejects(
        &MigrateCluster::request(ID)?.with(MigrateCluster::CLUSTER_SIZE, 4)?,
        ContractError::Limit,
    );
    let add = RedisReview::for_cluster::<AddEndpoints>(&old);
    let one = fixed()?;
    let endpoint = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &one)?;
    approved(&add).rejects(
        &AddEndpoints::request(ID, &[&endpoint])?,
        ContractError::Duplicate,
    );
    let change = RedisReview::for_cluster::<UpdateEndpoint>(&old);
    let public = EndpointSpecPublicNetworkSpec::object()?;
    let public_update =
        UpdateEndpoint::request(ENDPOINT)?.with(UpdateEndpoint::PUBLIC_NETWORK, &public)?;
    approved(&change).rejects(&public_update, ContractError::Intent);
    let _ = approved(&change.effects(&[PublicEndpoint])).exchange(
        public_update,
        Method::Patch,
        &format!("{BASE}/endpoints/{ENDPOINT}"),
        Some(r#"{"public_network":{}}"#),
        &super::public(),
    );
    Ok(())
}

#[test]
fn targets_require_an_exclusive_branch_and_one_address_strategy() -> Result<()> {
    use ContractError::{
        Combination, Duplicate, Intent as Denied, Limit, Missing, Scope, Value as Invalid,
    };
    let prior = read(&cluster())?;
    let evidence = RedisReview::for_cluster::<UpdateEndpoint>(&prior);
    let cx = approved(&evidence);
    cx.rejects(&UpdateEndpoint::request(ENDPOINT)?, Missing);
    cx.rejects(
        &UpdateEndpoint::request(OTHER)?.with(UpdateEndpoint::PRIVATE_NETWORK, &fixed()?)?,
        Scope,
    );
    cx.rejects(
        &UpdateEndpoint::request(ENDPOINT)?.with_null(UpdateEndpoint::PUBLIC_NETWORK)?,
        Invalid,
    );
    let public = EndpointSpecPublicNetworkSpec::object()?;
    cx.rejects(
        &UpdateEndpoint::request(ENDPOINT)?
            .with(UpdateEndpoint::PUBLIC_NETWORK, &public)?
            .with(UpdateEndpoint::PRIVATE_NETWORK, &fixed()?)?,
        Combination,
    );
    let base = || Private::object()?.with(Private::ID, NETWORK);
    for (private, error) in [
        (Private::object()?, Missing),
        (base()?, Combination),
        (base()?.with(Private::SERVICE_IPS, &[IP1, IP2])?, Limit),
        (
            base()?.with(Private::SERVICE_IPS, &[IP1, IP2, IP1])?,
            Duplicate,
        ),
        (
            base()?.with(Private::SERVICE_IPS, &[IP1, IP2, "10.0.0.2/32"])?,
            Duplicate,
        ),
        (
            base()?.with(Private::SERVICE_IPS, &[IP1, IP2, "::1/128"])?,
            Invalid,
        ),
        (
            base()?.with(Private::SERVICE_IPS, &[IP1, IP2, "10.0.0.4/33"])?,
            Invalid,
        ),
        (
            fixed()?.with(Private::IPAM_CONFIG, &Ipam::object()?)?,
            Combination,
        ),
    ] {
        cx.rejects(
            &UpdateEndpoint::request(ENDPOINT)?.with(UpdateEndpoint::PRIVATE_NETWORK, &private)?,
            error,
        );
    }
    let add = RedisReview::for_cluster::<AddEndpoints>(&prior);
    let spec = EndpointSpec::object()?.with(EndpointSpec::PUBLIC_NETWORK, &public)?;
    approved(&add.effects(&[PublicEndpoint]))
        .rejects(&AddEndpoints::request(ID, &[&spec])?, Duplicate);
    approved(&add).rejects(&AddEndpoints::request(ID, &[])?, Missing);
    approved(&add).rejects(
        &AddEndpoints::request(ID, &[&EndpointSpec::object()?])?,
        Combination,
    );
    let fixed = fixed()?;
    let spec = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &fixed)?;
    approved(&add).rejects(&AddEndpoints::request(ID, &[&spec, &spec])?, Duplicate);
    let set = RedisReview::for_cluster::<SetEndpoints>(&prior);
    approved(&set).rejects(&SetEndpoints::request(ID, &[&spec])?, Denied);
    approved(&set.effects(&[ReplaceEndpoints])).rejects(&SetEndpoints::request(ID, &[])?, Denied);
    Ok(())
}

#[test]
fn endpoint_response_must_retain_target_and_match_the_reviewed_addresses() -> Result<()> {
    let observed = read(&cluster())?;
    let path = format!("{BASE}/endpoints/{ENDPOINT}");
    let evidence = RedisReview::for_cluster::<GetEndpoint>(&observed);
    let request = GetEndpoint::request(ENDPOINT)?;
    for invalid in [
        public().replace(ENDPOINT, OTHER),
        private(ENDPOINT, "static"),
        public().replace("6379", "0"),
        public().replace("192.0.2.10", "::1"),
    ] {
        approved(&evidence).rejects_body(&request, &path, &invalid);
    }
    let update = RedisReview::for_cluster::<UpdateEndpoint>(&observed);
    let target = fixed()?;
    let request =
        UpdateEndpoint::request(ENDPOINT)?.with(UpdateEndpoint::PRIVATE_NETWORK, &target)?;
    let result = private(ENDPOINT, "static");
    for invalid in [
        result.replace(NETWORK, OTHER),
        result.replace("static", "ipam"),
        result.replace("fr-par-1", "fr-par-2"),
        result.replace("10.0.0.2", "10.0.0.6"),
        result.replace("10.0.0.2/24", "10.0.0.3/24"),
        public(),
    ] {
        failures::rejected(
            approved(&update),
            &request,
            Method::Patch,
            &path,
            Some(&static_body()),
            &invalid,
        )?;
    }
    let add = RedisReview::for_cluster::<AddEndpoints>(&observed);
    let spec = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &target)?;
    let path = format!("{BASE}/clusters/{ID}/endpoints");
    let payload = format!(r#"{{"endpoints":[{}]}}"#, static_body());
    let partial = format!(
        r#"{{"endpoints":[{}],"total_count":1}}"#,
        private(OTHER, "static")
    );
    failures::rejected(
        approved(&add),
        &AddEndpoints::request(ID, &[&spec])?,
        Method::Post,
        &path,
        Some(&payload),
        &partial,
    )?;
    Ok(())
}

#[test]
fn public_attachment_checks_combined_dormant_acl_coverage() -> Result<()> {
    let rules = format!(
        "{},{}",
        acl().replace("192.0.2.0/24", "0.0.0.0/1"),
        acl()
            .replace(ACL, OTHER)
            .replace("192.0.2.0/24", "128.0.0.0/1")
    );
    let existing = cluster()
        .replace(&public(), &private(ENDPOINT, "static"))
        .replace(&acl(), &rules);
    let old = read(&existing)?;
    let spec = EndpointSpecPublicNetworkSpec::object()?;
    let request = UpdateEndpoint::request(ENDPOINT)?.with(UpdateEndpoint::PUBLIC_NETWORK, &spec)?;
    let review = RedisReview::for_cluster::<UpdateEndpoint>(&old);
    approved(&review.effects(&[PublicEndpoint])).rejects(&request, ContractError::Intent);
    let both = review.effects(&[PublicEndpoint, WidenAcl]);
    let case = approved(&both);
    let _ = case
        .client::<UpdateEndpoint>(&[])
        .prepare(&request, case.intent)?;
    Ok(())
}

#[test]
fn public_attachment_checks_preexisting_tls_and_acl_and_cannot_piggyback_on_patch() -> Result<()> {
    let existing = cluster()
        .replace(&public(), &private(ENDPOINT, "static"))
        .replace(r#""tls_enabled":true"#, r#""tls_enabled":false"#)
        .replace(&acl(), "");
    let old = read(&existing)?;
    let spec = EndpointSpecPublicNetworkSpec::object()?;
    let request = UpdateEndpoint::request(ENDPOINT)?.with(UpdateEndpoint::PUBLIC_NETWORK, &spec)?;
    let review = RedisReview::for_cluster::<UpdateEndpoint>(&old);
    for effects in [
        &[PublicEndpoint, AllowPlaintext],
        &[PublicEndpoint, WidenAcl],
    ] {
        approved(&review.effects(effects)).rejects(&request, ContractError::Intent);
    }
    let all = review.effects(&[PublicEndpoint, AllowPlaintext, WidenAcl]);
    let _ = approved(&all).exchange(
        request,
        Method::Patch,
        &format!("{BASE}/endpoints/{ENDPOINT}"),
        Some(r#"{"public_network":{}}"#),
        &public(),
    );

    let patch = RedisReview::for_cluster::<UpdateCluster>(&old);
    let change = UpdateCluster::request(ID)?.with(UpdateCluster::NAME, "next")?;
    let result = existing.replace(r#""name":"cache""#, r#""name":"next""#);
    for invalid in [
        result.replace(&private(ENDPOINT, "static"), &public()),
        result.replace(NETWORK, OTHER),
        result.replace("10.0.0.2", "10.0.0.6"),
        result.replace(r#""acl_rules":[]"#, &format!(r#""acl_rules":[{}]"#, acl())),
    ] {
        failures::rejected(
            approved(&patch),
            &change,
            Method::Patch,
            &format!("{BASE}/clusters/{ID}"),
            Some(r#"{"name":"next"}"#),
            &invalid,
        )?;
    }
    Ok(())
}

#[test]
fn private_order_does_not_authorize_an_unexpected_public_endpoint() -> Result<()> {
    let versions = versions()?;
    let nodes = catalog(stock())?;
    let review = create(&versions, &nodes);
    let ipam = Ipam::object()?;
    let network = Private::object()?
        .with(Private::ID, NETWORK)?
        .with(Private::IPAM_CONFIG, &ipam)?;
    let spec = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &network)?;
    let entries = [&spec];
    let password = sample_password(12);
    let request = CreateCluster::request(PROJECT, VERSION, SKU, "cache-user", &password, 3)?
        .with(CreateCluster::NAME, "cache")?
        .with(CreateCluster::ENDPOINTS, &entries)?
        .with(CreateCluster::TLS_ENABLED, true)?;
    let path = format!("{BASE}/clusters");
    let body = format!(
        concat!(
            r#"{{"project_id":"{}","name":"cache","version":"7.0.5","node_type":"RED1-micro","#,
            r#""user_name":"cache-user","password":"{}","cluster_size":3,"#,
            r#""endpoints":[{{"private_network":{{"id":"{}","ipam_config":{{}}}}}}],"tls_enabled":true}}"#
        ),
        PROJECT, password, NETWORK
    );
    for invalid in [
        cluster(),
        cluster().replace(&public(), &private(ENDPOINT, "static")),
        cluster().replace(
            &public(),
            &format!("{},{}", public(), private(OTHER, "ipam")),
        ),
    ] {
        failures::rejected(
            approved(&review),
            &request,
            Method::Post,
            &path,
            Some(&body),
            &invalid,
        )?;
    }
    let reply = cluster()
        .replace(&public(), &private(ENDPOINT, "ipam"))
        .replace(&acl(), "");
    let _ = approved(&review).exchange(request, Method::Post, &path, Some(&body), &reply);
    Ok(())
}
