use super::super::*;
use super::IMAGE;
use crate::control::containers::v1beta1::api::*;

mod hooks;

const BASE: &str = "/containers/v1beta1/regions/fr-par";

fn change<'a>(item: &'a Change<'a>) -> Case<'a> {
    review(Track::ContainersBeta1, item)
}

#[test]
fn shared_namespace_and_protected_edits() -> Result<()> {
    let ns = namespace();
    let path = format!("{BASE}/namespaces/{NS}");
    let created = change(&Change::CreateNamespace("example", Environment::default())).exchange(
        CreateNamespace::request("example", PROJECT)?,
        Method::Post,
        &format!("{BASE}/namespaces"),
        Some(&format!(r#"{{"name":"example","project_id":"{PROJECT}"}}"#)),
        &ns,
    );
    assert_eq!(created.data()?.deployment()?, Deployment::Ready);
    let list = read().exchange(
        ListNamespaces::request()?
            .with(ListNamespaces::PAGE_SIZE, 2)?
            .with(ListNamespaces::PROJECT_ID, PROJECT)?,
        Method::Get,
        &format!("{BASE}/namespaces?page_size=2&project_id={PROJECT}"),
        None,
        &page("namespaces", &ns),
    );
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let _ = read().exchange(GetNamespace::request(NS)?, Method::Get, &path, None, &ns);
    let variable = Secret::object()?
        .with(Secret::KEY, "SAMPLE")?
        .with(Secret::VALUE, "inert")?;
    let entries = [&variable];
    let update = UpdateNamespace::request(NS)?
        .with(
            UpdateNamespace::ENVIRONMENT_VARIABLES,
            &[("MODE", "offline")],
        )?
        .with(UpdateNamespace::SECRET_ENVIRONMENT_VARIABLES, &entries)?;
    assert!(!format!("{update:?}").contains("inert"));
    let env = Environment {
        plain: Some(&["MODE"]),
        secrets: &[SecretEdit::Set("SAMPLE")],
    };
    let expected=ns.replace(r#""status""#,r#""environment_variables":{"MODE":"offline"},"secret_environment_variables":[{"key":"SAMPLE","hashed_value":"redacted"}],"status""#);
    let _=change(&Change::UpdateNamespace(rid(NS),Deployment::Ready,env)).exchange(update,Method::Patch,&path,
        Some(r#"{"environment_variables":{"MODE":"offline"},"secret_environment_variables":[{"key":"SAMPLE","value":"inert"}]}"#),&expected);
    let deleting = change(&Change::DeleteNamespace(rid(NS), Deployment::Ready)).exchange(
        DeleteNamespace::request(NS)?,
        Method::Delete,
        &path,
        None,
        &ns.replace("ready", "deleting"),
    );
    assert_eq!(deleting.data()?.deployment()?, Deployment::Deleting);
    Ok(())
}

#[test]
fn legacy_deployment_with_mb_limits_and_redeploy_semantics() -> Result<()> {
    let path = format!("{BASE}/containers/{WORK}");
    let out = format!(
        r#"{{"id":"{WORK}","namespace_id":"{NS}","name":"runner","registry_image":"{IMAGE}","memory_limit":256,"cpu_limit":140,"min_scale":0,"max_scale":3,"privacy":"private","status":"ready","http_option":"redirected"}}"#
    );
    let policy = ContainerPolicy {
        image: Some(IMAGE),
        cpu: Some(140),
        settings: Policy {
            memory: Some(256),
            privacy: Some("private"),
            http: Some("redirected"),
            ..Policy::default()
        },
        ..ContainerPolicy::default()
    };
    let create = CreateContainer::request(NS, "runner", "private", IMAGE)?
        .with(CreateContainer::CPU_LIMIT, 140)?
        .with(CreateContainer::MEMORY_LIMIT, 256)?
        .with(CreateContainer::HTTP_OPTION, "redirected")?;
    let evidence = Change::Container(ContainerChange::Create(rid(NS), "runner", &policy));
    review(Track::ContainersV1, &evidence).rejects(&create, ContractError::Intent);
    let _=change(&evidence).exchange(create,Method::Post,&format!("{BASE}/containers"),
        Some(&format!(r#"{{"namespace_id":"{NS}","name":"runner","memory_limit":256,"cpu_limit":140,"privacy":"private","registry_image":"{IMAGE}","http_option":"redirected"}}"#)),&out);
    let _ = read().exchange(
        ListContainers::request(NS)?,
        Method::Get,
        &format!("{BASE}/containers?namespace_id={NS}"),
        None,
        &page("containers", &out),
    );
    let _ = read().exchange(GetContainer::request(WORK)?, Method::Get, &path, None, &out);
    let updated = ContainerPolicy {
        settings: Policy {
            minimum: Some(0),
            maximum: Some(3),
            ..Policy::default()
        },
        ..ContainerPolicy::default()
    };
    let update = Change::Container(ContainerChange::Update(existing(), &updated));
    change(&update).rejects(
        &UpdateContainer::request(WORK)?.with(UpdateContainer::REDEPLOY, false)?,
        ContractError::Combination,
    );
    let _ = change(&update).exchange(
        UpdateContainer::request(WORK)?
            .with(UpdateContainer::MIN_SCALE, 0)?
            .with(UpdateContainer::MAX_SCALE, 3)?
            .with(UpdateContainer::REDEPLOY, true)?,
        Method::Patch,
        &path,
        Some(r#"{"min_scale":0,"max_scale":3,"redeploy":true}"#),
        &out,
    );
    let _ = change(&Change::Container(ContainerChange::Rollout(
        existing(),
        IMAGE,
    )))
    .exchange(
        DeployContainer::request(WORK)?,
        Method::Post,
        &format!("{path}/deploy"),
        Some("{}"),
        &out.replace("ready", "pending"),
    );
    let _ = change(&Change::Container(ContainerChange::Delete(existing()))).exchange(
        DeleteContainer::request(WORK)?,
        Method::Delete,
        &path,
        None,
        &out.replace("ready", "deleting"),
    );
    Ok(())
}
