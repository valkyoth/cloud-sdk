use super::*;
use crate::control::containers::v1::api::*;

mod beta;
mod failures;
mod triggers;

const BASE: &str = "/containers/v1/regions/fr-par";
const IMAGE: &str = "rg.fr-par.scw.cloud/sample/runner:v2";

fn change<'a>(item: &'a Change<'a>) -> Case<'a> {
    review(Track::ContainersV1, item)
}

fn container() -> String {
    format!(
        r#"{{"id":"{WORK}","namespace_id":"{NS}","name":"runner","image":"{IMAGE}","memory_limit_bytes":268435456,"mvcpu_limit":140,"min_scale":0,"max_scale":3,"privacy":"private","status":"ready","https_connections_only":true,"default_public_endpoint_enabled":false,"port":8080}}"#
    )
}

#[test]
fn ga_namespace_and_map_replacement() -> Result<()> {
    let path = format!("{BASE}/namespaces/{NS}");
    let out = namespace();
    let _ = read().exchange(
        ListNamespaces::request()?.with(ListNamespaces::PROJECT_ID, PROJECT)?,
        Method::Get,
        &format!("{BASE}/namespaces?project_id={PROJECT}"),
        None,
        &page("namespaces", &out),
    );
    let _ = read().exchange(GetNamespace::request(NS)?, Method::Get, &path, None, &out);
    let request = CreateNamespace::request(PROJECT, "example")?.with(
        CreateNamespace::SECRET_ENVIRONMENT_VARIABLES,
        &[("EXAMPLE", "placeholder")],
    )?;
    let env = Environment {
        secrets: &[SecretEdit::Set("EXAMPLE")],
        ..Environment::default()
    };
    assert!(!format!("{request:?}").contains("placeholder"));
    let reply=change(&Change::CreateNamespace("example",env)).exchange(request,Method::Post,&format!("{BASE}/namespaces"),
        Some(&format!(r#"{{"project_id":"{PROJECT}","name":"example","secret_environment_variables":{{"EXAMPLE":"placeholder"}}}}"#)),
        &out.replace(r#""status""#,r#""secret_environment_variables":{"EXAMPLE":"protected"},"status""#));
    assert_eq!(reply.data()?.deployment()?, Deployment::Ready);
    assert!(!format!("{reply:?}").contains("protected"));
    let clear =
        UpdateNamespace::request(NS)?.with(UpdateNamespace::SECRET_ENVIRONMENT_VARIABLES, &[])?;
    change(&Change::UpdateNamespace(
        rid(NS),
        Deployment::Ready,
        Environment::default(),
    ))
    .rejects(&clear, ContractError::Intent);
    let env = Environment {
        secrets: &[SecretEdit::ClearMap],
        ..Environment::default()
    };
    let _ = change(&Change::UpdateNamespace(rid(NS), Deployment::Ready, env)).exchange(
        clear,
        Method::Patch,
        &path,
        Some(r#"{"secret_environment_variables":{}}"#),
        &out.replace(
            r#""status""#,
            r#""secret_environment_variables":{},"status""#,
        ),
    );
    let _ = change(&Change::DeleteNamespace(rid(NS), Deployment::Ready)).exchange(
        DeleteNamespace::request(NS)?,
        Method::Delete,
        &path,
        None,
        &out.replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn ga_byte_limits_public_endpoint_and_redeployment() -> Result<()> {
    let path = format!("{BASE}/containers/{WORK}");
    let out = container();
    let policy = ContainerPolicy {
        image: Some(IMAGE),
        memory_bytes: Some(268_435_456),
        cpu: Some(140),
        https: Some(true),
        default_public: Some(false),
        settings: Policy {
            privacy: Some("private"),
            minimum: Some(0),
            maximum: Some(3),
            ..Policy::default()
        },
        ..ContainerPolicy::default()
    };
    let request = CreateContainer::request(NS, "runner", "private", IMAGE)?
        .with(CreateContainer::PORT, 8080)?
        .with(CreateContainer::MVCPU_LIMIT, 140)?
        .with(CreateContainer::MIN_SCALE, 0)?
        .with(CreateContainer::MAX_SCALE, 3)?
        .with(CreateContainer::MEMORY_LIMIT_BYTES, 268_435_456)?
        .with(CreateContainer::ENABLE_DEFAULT_PUBLIC_ENDPOINT, false)?
        .with(CreateContainer::HTTPS_CONNECTIONS_ONLY, true)?;
    let _=change(&Change::Container(ContainerChange::Create(rid(NS),"runner",&policy))).exchange(
        request,Method::Post,&format!("{BASE}/containers"),
        Some(&format!(r#"{{"namespace_id":"{NS}","name":"runner","min_scale":0,"max_scale":3,"memory_limit_bytes":268435456,"mvcpu_limit":140,"privacy":"private","image":"{IMAGE}","port":8080,"https_connections_only":true,"enable_default_public_endpoint":false}}"#)),&out);
    let page = read().exchange(
        ListContainers::request()?
            .with(ListContainers::PAGE_SIZE, 2)?
            .with(ListContainers::PROJECT_ID, PROJECT)?
            .with(ListContainers::NAMESPACE_ID, NS)?,
        Method::Get,
        &format!("{BASE}/containers?page_size=2&project_id={PROJECT}&namespace_id={NS}"),
        None,
        &page("containers", &out),
    );
    assert_eq!(page.page().and_then(Page::total), Some(1));
    let _ = read().exchange(GetContainer::request(WORK)?, Method::Get, &path, None, &out);
    let update = ContainerPolicy {
        https: Some(true),
        ..ContainerPolicy::default()
    };
    let _ = change(&Change::Container(ContainerChange::Update(
        existing(),
        &update,
    )))
    .exchange(
        UpdateContainer::request(WORK)?.with(UpdateContainer::HTTPS_CONNECTION_ONLY, true)?,
        Method::Patch,
        &path,
        Some(r#"{"https_connection_only":true}"#),
        &out,
    );
    let rolling = change(&Change::Container(ContainerChange::Rollout(
        existing(),
        IMAGE,
    )))
    .exchange(
        RedeployContainer::request(WORK)?,
        Method::Post,
        &format!("{path}/redeploy"),
        Some("{}"),
        &out.replace("ready", "updating"),
    );
    assert_eq!(rolling.data()?.deployment()?, Deployment::Pending);
    let _ = change(&Change::Container(ContainerChange::Delete(existing()))).exchange(
        DeleteContainer::request(WORK)?,
        Method::Delete,
        &path,
        None,
        &out.replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn ga_domain_and_tags() -> Result<()> {
    let path = format!("{BASE}/domains/{OTHER}");
    let out = format!(
        r#"{{"id":"{OTHER}","container_id":"{WORK}","tags":["reviewed"],"hostname":"{HOST}","status":"ready"}}"#
    );
    let _ = change(&Change::CreateDomain(rid(WORK), HOST)).exchange(
        CreateDomain::request(WORK, HOST)?,
        Method::Post,
        &format!("{BASE}/domains"),
        Some(&format!(
            r#"{{"container_id":"{WORK}","hostname":"{HOST}"}}"#
        )),
        &out,
    );
    let _ = read().exchange(GetDomain::request(OTHER)?, Method::Get, &path, None, &out);
    let _ = read().exchange(
        ListDomains::request()?
            .with(ListDomains::PROJECT_ID, PROJECT)?
            .with(ListDomains::CONTAINER_ID, WORK)?,
        Method::Get,
        &format!("{BASE}/domains?project_id={PROJECT}&container_id={WORK}"),
        None,
        &page("domains", &out),
    );
    let _ = change(&Change::Container(ContainerChange::UpdateDomain(rid(
        OTHER,
    ))))
    .exchange(
        UpdateDomain::request(OTHER)?.with(UpdateDomain::TAGS, &["reviewed"])?,
        Method::Patch,
        &path,
        Some(r#"{"tags":["reviewed"]}"#),
        &out,
    );
    let _ = change(&Change::DeleteDomain(rid(OTHER))).exchange(
        DeleteDomain::request(OTHER)?,
        Method::Delete,
        &path,
        None,
        &out.replace("ready", "deleting"),
    );
    invalid(
        read(),
        &GetDomain::request(OTHER)?,
        &out.replace(HOST, "https://work.example.com"),
        ContractError::Value,
    );
    Ok(())
}

fn encoded(data: &[u8]) -> String {
    let mut buffer = [0; 1024];
    let len = ok(base64_ng::STANDARD.encode_slice(data, &mut buffer));
    String::from(ok(core::str::from_utf8(
        buffer.get(..len).unwrap_or_default(),
    )))
}

#[test]
fn ca_is_a_bounded_json_file_not_a_download_or_trust_decision() -> Result<()> {
    // Inert sequence framing only, no real certificate or key.
    let mut der = alloc::vec![0x30, 0x81, 0x80, 0x30];
    der.resize(131, 0);
    let pem = format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        encoded(&der)
    );
    let content = encoded(pem.as_bytes());
    let reply = format!(
        r#"{{"name":"sample.pem","content_type":"application/x-pem-file","content":"{content}"}}"#
    );
    let _ = read().exchange(
        GetPrivateEndpointCertificateAuthority::request()?,
        Method::Get,
        &format!("{BASE}/private-endpoint-ca"),
        None,
        &reply,
    );
    for other in [
        reply.replace("sample.pem", "../sample.pem"),
        reply.replace("application/x-pem-file", "text/html"),
        reply.replace(&content, &encoded(b"not PEM")),
        reply.replace(
            &content,
            &encoded(pem.replace(&encoded(&der), "MQ==").as_bytes()),
        ),
    ] {
        invalid(
            read(),
            &GetPrivateEndpointCertificateAuthority::request()?,
            &other,
            ContractError::Value,
        );
    }
    Ok(())
}
