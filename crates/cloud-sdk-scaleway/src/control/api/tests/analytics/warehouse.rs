use super::super::super::analytics::warehouse::{Action, Existing, Exposure, Sizing, State};
use super::*;
use crate::control::datawarehouse::v1beta1::api::*;

const BASE: &str = "/datawarehouse/v1beta1/regions/fr-par";
const SHAPE: Sizing = Sizing {
    minimum: 2,
    maximum: 4,
    replicas: 2,
    shards: 1,
    ram_per_cpu: 8,
};

fn ready_deployment() -> Existing<'static> {
    Existing {
        id: rid(ITEM),
        state: State::Ready,
    }
}

fn endpoint() -> String {
    format!(
        r#"{{"id":"{LINK}","region":"fr-par","private_network":{{"private_network_id":"{NETWORK}","nodes":[{{"node_name":"db-a","shard":1,"replica":1,"ip_address":"10.2.0.4"}}]}},"dns_record":"db.example.com","services":[{{"protocol":"https","port":8443}}]}}"#
    )
}
fn deployment(state: &str) -> String {
    format!(
        r#"{{"id":"{ITEM}","project_id":"{PROJECT}","organization_id":"{ORG}","name":"sales","tags":["daily"],"region":"fr-par","srn":"srn://datawarehouse.scw.eu/regions/fr-par/deployments/{ITEM}","status":"{state}","version":"v25","replica_count":2,"shard_count":1,"cpu_min":2,"cpu_max":4,"ram_per_cpu":8,"move_factor":0.25,"kms_key_id":"{OTHER}","endpoints":[{}]}}"#,
        endpoint()
    )
}

#[test]
fn provision_with_key_and_reviewed_private_network() -> Result<()> {
    let network = EndpointSpecPrivateNetworkSummary::object()?.with(
        EndpointSpecPrivateNetworkSummary::PRIVATE_NETWORK_ID,
        NETWORK,
    )?;
    let spec = EndpointSpec::object()?.with(EndpointSpec::PRIVATE_NETWORK, &network)?;
    let endpoints = [&spec];
    let password = sample_password(16);
    let request = CreateDeployment::request(CreateDeploymentFields {
        project_id: PROJECT,
        name: "sales",
        version: "v25",
        replica_count: 2,
        shard_count: 1,
        password: &password,
        cpu_min: 2,
        cpu_max: 4,
        endpoints: &endpoints,
        ram_per_cpu: 8,
    })?
    .with(CreateDeployment::KMS_KEY_ID, OTHER)?
    .with(CreateDeployment::MOVE_FACTOR, 0.25)?
    .with(CreateDeployment::TAGS, &["daily"])?;
    assert!(!format!("{request:?}").contains(&password));
    let expected = [Exposure::Private(rid(NETWORK))];
    let approval = Change::Warehouse(Action::Create {
        name: "sales",
        version: "v25",
        sizing: SHAPE,
        endpoints: &expected,
        kms: Some(rid(OTHER)),
        move_factor: Some(0.25),
    });
    let body = format!(
        r#"{{"project_id":"{PROJECT}","name":"sales","tags":["daily"],"version":"v25","replica_count":2,"shard_count":1,"password":"{password}","cpu_min":2,"cpu_max":4,"endpoints":[{{"private_network":{{"private_network_id":"{NETWORK}"}}}}],"ram_per_cpu":8,"move_factor":0.25,"kms_key_id":"{OTHER}"}}"#
    );
    read().rejects(&request, ContractError::Intent);
    let response = deployment("creating");
    invalid(
        review(&approval),
        &request,
        &response.replace(NETWORK, ORG),
        ContractError::Scope,
    );
    invalid(
        review(&approval),
        &request,
        &response.replace(OTHER, NETWORK),
        ContractError::Scope,
    );
    let reply = review(&approval).exchange(
        request,
        Method::Post,
        &format!("{BASE}/deployments"),
        Some(&body),
        &response,
    );
    assert_eq!(reply.data()?.warehouse_state()?, State::Pending);
    Ok(())
}

#[test]
fn inspect_resize_stop_start_delete() -> Result<()> {
    let base = format!("{BASE}/deployments");
    let path = format!("{base}/{ITEM}");
    let out = deployment("ready");
    let list = read().exchange(
        ListDeployments::request()?
            .with(ListDeployments::PAGE_SIZE, 2)?
            .with(ListDeployments::TAGS, &["daily"])?
            .with(ListDeployments::PROJECT_ID, PROJECT)?,
        Method::Get,
        &format!("{base}?tags=daily&project_id={PROJECT}&page_size=2"),
        None,
        &page("deployments", &out),
    );
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let detail = read().exchange(
        GetDeployment::request(ITEM)?,
        Method::Get,
        &path,
        None,
        &out,
    );
    let sizing = detail.data()?.warehouse_sizing()?;
    assert!(sizing == SHAPE);
    let prior = Existing {
        id: rid(ITEM),
        state: detail.data()?.warehouse_state()?,
    };
    let after = Sizing {
        maximum: 6,
        ..sizing
    };
    let resize = Change::Warehouse(Action::Update {
        deployment: prior,
        before: sizing,
        after,
        move_factor: None,
    });
    let changed = out.replace(r#""cpu_max":4"#, r#""cpu_max":6"#);
    let _ = review(&resize).exchange(
        UpdateDeployment::request(ITEM)?.with(UpdateDeployment::CPU_MAX, 6)?,
        Method::Patch,
        &path,
        Some(r#"{"cpu_max":6}"#),
        &changed,
    );
    let stopped = review(&Change::Warehouse(Action::Stop(prior))).exchange(
        StopDeployment::request(ITEM)?,
        Method::Post,
        &format!("{path}/stop"),
        Some("{}"),
        &changed.replace("ready", "stopped"),
    );
    let off = Existing {
        state: stopped.data()?.warehouse_state()?,
        ..prior
    };
    let _ = review(&Change::Warehouse(Action::Start(off))).exchange(
        StartDeployment::request(ITEM)?,
        Method::Post,
        &format!("{path}/start"),
        Some("{}"),
        &changed,
    );
    let _ = review(&Change::Warehouse(Action::Delete(prior))).exchange(
        DeleteDeployment::request(ITEM)?,
        Method::Delete,
        &path,
        None,
        &changed.replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn database_identity_and_admin_access() -> Result<()> {
    let base = format!("{BASE}/deployments/{ITEM}");
    let db = format!(
        r#"{{"deployment_id":"{ITEM}","name":"orders","size":20,"srn":"srn://datawarehouse.scw.eu/regions/fr-par/deployments/{ITEM}/databases/orders"}}"#
    );
    let parent = ready_deployment();
    let _ = review(&Change::Warehouse(Action::CreateDatabase(parent, "orders"))).exchange(
        CreateDatabase::request(ITEM, "orders")?,
        Method::Post,
        &format!("{base}/databases"),
        Some(r#"{"name":"orders"}"#),
        &db,
    );
    let _ = read().exchange(
        ListDatabases::request(ITEM)?.with(ListDatabases::PAGE, 1)?,
        Method::Get,
        &format!("{base}/databases?page=1"),
        None,
        &page("databases", &db),
    );
    let _ = review(&Change::Warehouse(Action::DeleteDatabase(parent, "orders"))).exchange(
        DeleteDatabase::request(ITEM, "orders")?,
        Method::Delete,
        &format!("{base}/databases/orders"),
        None,
        "",
    );
    let user = format!(
        r#"{{"deployment_id":"{ITEM}","name":"reader","is_admin":false,"srn":"srn://datawarehouse.scw.eu/regions/fr-par/deployments/{ITEM}/users/reader"}}"#
    );
    let initial = sample_password(16);
    let _ = review(&Change::Warehouse(Action::CreateUser(
        parent, "reader", false,
    )))
    .exchange(
        CreateUser::request(ITEM, "reader", &initial, false)?,
        Method::Post,
        &format!("{base}/users"),
        Some(&format!(
            r#"{{"name":"reader","password":"{initial}","is_admin":false}}"#
        )),
        &user,
    );
    let _ = read().exchange(
        ListUsers::request(ITEM)?.with(ListUsers::NAME, "reader")?,
        Method::Get,
        &format!("{base}/users?name=reader"),
        None,
        &page("users", &user),
    );
    let changed = sample_password(17);
    let patch = UpdateUser::request(ITEM, "reader")?
        .with(UpdateUser::IS_ADMIN, true)?
        .with(UpdateUser::PASSWORD, &changed)?;
    let item = format!("{base}/users/reader");
    let expected = Change::Warehouse(Action::UpdateUser {
        deployment: parent,
        name: "reader",
        rotate: true,
        admin: Some(true),
    });
    invalid(review(&expected), &patch, &user, ContractError::Scope);
    let _ = review(&expected).exchange(
        patch,
        Method::Patch,
        &item,
        Some(&format!(r#"{{"password":"{changed}","is_admin":true}}"#)),
        &user.replace("false", "true"),
    );
    // The pinned contract includes an empty JSON object only for the user deletion.
    let _ = review(&Change::Warehouse(Action::DeleteUser(parent, "reader"))).exchange(
        DeleteUser::request(ITEM, "reader")?,
        Method::Delete,
        &item,
        Some("{}"),
        "",
    );
    Ok(())
}

#[test]
fn endpoint_visibility_and_regional_catalogs() -> Result<()> {
    let public = EndpointSpecPublicDetails::object()?;
    let spec = EndpointSpec::object()?.with(EndpointSpec::PUBLIC, &public)?;
    let parent = ready_deployment();
    let request = CreateEndpoint::request(ITEM, &spec)?;
    let expected = Change::Warehouse(Action::CreateEndpoint(parent, Exposure::Public));
    review(&Change::Warehouse(Action::CreateEndpoint(
        parent,
        Exposure::Private(rid(NETWORK)),
    )))
    .rejects(&request, ContractError::Intent);
    invalid(
        review(&expected),
        &request,
        &endpoint(),
        ContractError::Scope,
    );
    let _ = review(&expected).exchange(
        request,
        Method::Post,
        &format!("{BASE}/endpoints"),
        Some(&format!(
            r#"{{"deployment_id":"{ITEM}","endpoint":{{"public":{{}}}}}}"#
        )),
        &format!(r#"{{"id":"{LINK}","region":"fr-par","public":{{}}}}"#),
    );
    let _ = review(&Change::Warehouse(Action::DeleteEndpoint(
        parent,
        rid(LINK),
    )))
    .exchange(
        DeleteEndpoint::request(LINK)?,
        Method::Delete,
        &format!("{BASE}/endpoints/{LINK}"),
        None,
        "",
    );
    let _ = catalog().exchange(
        ListVersions::request()?.with(ListVersions::VERSION, "v25")?,
        Method::Get,
        &format!("{BASE}/versions?version=v25"),
        None,
        &page("versions", r#"{"version":"v25"}"#),
    );
    let preset = r#"{"name":"basic","category":"small","cpu_min":2,"cpu_max":4,"replica_count":2,"shard_count":1,"ram_per_cpu":8}"#;
    let _ = catalog().exchange(
        ListPresets::request()?.with(ListPresets::PAGE_SIZE, 2)?,
        Method::Get,
        &format!("{BASE}/presets?page_size=2"),
        None,
        &page("presets", preset),
    );
    Ok(())
}

fn encode(bytes: &[u8]) -> String {
    let mut buffer = [0; 1024];
    let len = ok(base64_ng::STANDARD.encode_slice(bytes, &mut buffer));
    String::from(ok(core::str::from_utf8(
        buffer.get(..len).unwrap_or_default(),
    )))
}

#[test]
fn scoped_tls_file_is_never_an_implicit_download() -> Result<()> {
    // Inert sequence framing only. No actual certificate material.
    let mut sequence = alloc::vec![0x30, 0x81, 0x80, 0x30];
    sequence.resize(131, 0);
    let pem = format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        encode(&sequence)
    );
    let bytes = encode(pem.as_bytes());
    let json = format!(
        r#"{{"name":"sample.pem","content_type":"application/x-pem-file","content":"{bytes}"}}"#
    );
    let get = GetDeploymentCertificate::request(ITEM)?;
    Case {
        intent: Intent::default(),
        ..read()
    }
    .rejects(&get, ContractError::Intent);
    for other in [
        json.replace("sample.pem", "../sample.pem"),
        json.replace("application/x-pem-file", "text/html"),
        json.replace(&bytes, &encode(b"not PEM")),
        json.replace(
            &bytes,
            &encode(pem.replace(&encode(&sequence), "MAA=").as_bytes()),
        ),
    ] {
        invalid(read(), &get, &other, ContractError::Value);
    }
    let _ = read().exchange(
        get,
        Method::Get,
        &format!("{BASE}/deployments/{ITEM}/certificate"),
        None,
        &json,
    );
    Ok(())
}

#[test]
fn stale_deployment_and_risky_changes() -> Result<()> {
    let parent = ready_deployment();
    review(&Change::Warehouse(Action::Start(parent)))
        .rejects(&StartDeployment::request(ITEM)?, ContractError::Intent);
    let stale = Existing {
        state: State::Pending,
        ..parent
    };
    review(&Change::Warehouse(Action::Delete(stale)))
        .rejects(&DeleteDeployment::request(ITEM)?, ContractError::Intent);
    let same = Change::Warehouse(Action::Update {
        deployment: parent,
        before: SHAPE,
        after: SHAPE,
        move_factor: None,
    });
    review(&same).rejects(&UpdateDeployment::request(ITEM)?, ContractError::Missing);
    review(&same).rejects(
        &UpdateDeployment::request(ITEM)?.with(UpdateDeployment::CPU_MIN, 7)?,
        ContractError::Value,
    );
    review(&same).rejects(
        &UpdateDeployment::request(ITEM)?.with_null(UpdateDeployment::CPU_MIN)?,
        ContractError::Value,
    );
    review(&same).rejects(
        &UpdateDeployment::request(ITEM)?.with(UpdateDeployment::REPLICA_COUNT, 3)?,
        ContractError::Intent,
    );
    review(&same).rejects(
        &UpdateDeployment::request(ITEM)?.with(UpdateDeployment::MOVE_FACTOR, 1.1)?,
        ContractError::Value,
    );
    let assumed = Change::Warehouse(Action::UpdateUser {
        deployment: parent,
        name: "reader",
        rotate: true,
        admin: None,
    });
    review(&assumed).rejects(
        &UpdateUser::request(ITEM, "reader")?.with(UpdateUser::IS_ADMIN, true)?,
        ContractError::Intent,
    );
    let short = sample_password(5);
    review(&assumed).rejects(
        &UpdateUser::request(ITEM, "reader")?.with(UpdateUser::PASSWORD, &short)?,
        ContractError::Value,
    );
    review(&Change::Warehouse(Action::DeleteDatabase(parent, "system"))).rejects(
        &DeleteDatabase::request(ITEM, "system")?,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn warehouse_reply_identity_scope_and_service_bounds() -> Result<()> {
    let out = deployment("ready");
    for other in [
        out.replace(PROJECT, ORG),
        out.replace("fr-par", "nl-ams"),
        out.replace(ITEM, NETWORK),
    ] {
        invalid(
            read(),
            &GetDeployment::request(ITEM)?,
            &other,
            ContractError::Scope,
        );
    }
    for bad in [
        out.replace("10.2.0.4", "127.0.0.1"),
        out.replace("8443", "70000"),
        out.replace("db.example.com", "https://unrelated.example.com"),
        out.replace("0.25", "2.5"),
        out.replace(r#""status""#, r#""password":"inert","status""#),
    ] {
        invalid(
            read(),
            &GetDeployment::request(ITEM)?,
            &bad,
            ContractError::Value,
        );
    }
    let user = format!(
        r#"{{"name":"reader","is_admin":false,"deployment_id":"{ITEM}","srn":"srn://datawarehouse.scw.eu/regions/fr-par/deployments/{OTHER}/users/reader"}}"#
    );
    invalid(
        read(),
        &ListUsers::request(ITEM)?,
        &page("users", &user),
        ContractError::Scope,
    );
    read().rejects(&ListDeployments::request()?, ContractError::Missing);
    read().rejects(&ListVersions::request()?, ContractError::Scope);
    Ok(())
}
