use super::*;
use crate::control::functions::v1beta1::api::*;
use crate::endpoint::S3Address;
use crate::identity::BucketName;
mod failures;
mod hooks;

const BASE: &str = "/functions/v1beta1/regions/fr-par";

fn change<'a>(item: &'a Change<'a>) -> Case<'a> {
    review(Track::FunctionsBeta1, item)
}

fn function(state: &str) -> String {
    format!(
        r#"{{"id":"{WORK}","namespace_id":"{NS}","name":"runner","runtime":"python312","privacy":"private","min_scale":0,"max_scale":2,"timeout":"30s","memory_limit":256,"status":"{state}","region":"fr-par"}}"#
    )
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
fn functions_creation_staged_secret_removal_deployment_and_runtime_catalog() -> Result<()> {
    let path = format!("{BASE}/functions/{WORK}");
    let created = function("created");
    let policy = Policy {
        minimum: Some(0),
        maximum: Some(2),
        memory: Some(256),
        timeout: Some("30s"),
        privacy: Some("private"),
        ..Policy::default()
    };
    let request = CreateFunction::request("runner", NS, "python312", "private")?
        .with(CreateFunction::TIMEOUT, "30s")?
        .with(CreateFunction::MIN_SCALE, 0)?
        .with(CreateFunction::MAX_SCALE, 2)?
        .with(CreateFunction::MEMORY_LIMIT, 256)?;
    let _=change(&Change::CreateFunction(rid(NS),"runner","python312",policy)).exchange(
        request,Method::Post,&format!("{BASE}/functions"),
        Some(&format!(r#"{{"name":"runner","namespace_id":"{NS}","min_scale":0,"max_scale":2,"runtime":"python312","memory_limit":256,"timeout":"30s","privacy":"private"}}"#)),&created);
    let _ = read().exchange(
        ListFunctions::request(NS)?,
        Method::Get,
        &format!("{BASE}/functions?namespace_id={NS}"),
        None,
        &page("functions", &created),
    );
    let _ = read().exchange(
        GetFunction::request(WORK)?,
        Method::Get,
        &path,
        None,
        &created,
    );
    let remove = Secret::object()?.with(Secret::KEY, "OLD")?;
    let env = Environment {
        secrets: &[SecretEdit::Remove("OLD")],
        ..Environment::default()
    };
    let _ = change(&Change::UpdateFunction(
        existing(),
        Redeploy::StageOnly,
        Policy {
            environment: env,
            ..Policy::default()
        },
    ))
    .exchange(
        UpdateFunction::request(WORK)?
            .with(UpdateFunction::REDEPLOY, false)?
            .with(UpdateFunction::SECRET_ENVIRONMENT_VARIABLES, &[&remove])?,
        Method::Patch,
        &path,
        Some(r#"{"redeploy":false,"secret_environment_variables":[{"key":"OLD"}]}"#),
        &created.replace(
            r#""status""#,
            r#""secret_environment_variables":[],"status""#,
        ),
    );
    let deployed = change(&Change::DeployFunction(existing())).exchange(
        DeployFunction::request(WORK)?,
        Method::Post,
        &format!("{path}/deploy"),
        Some("{}"),
        &function("pending"),
    );
    assert_eq!(deployed.data()?.deployment()?, Deployment::Pending);
    let _ = change(&Change::DeleteFunction(existing())).exchange(
        DeleteFunction::request(WORK)?,
        Method::Delete,
        &path,
        None,
        &function("deleting"),
    );
    let _ = Case {
        account: AccountScope::Unscoped,
        ..read()
    }
    .exchange(
        ListFunctionRuntimes::request()?,
        Method::Get,
        &format!("{BASE}/runtimes"),
        None,
        r#"{"runtimes":[{"name":"python312","status":"available"}],"total_count":1}"#,
    );
    Ok(())
}

#[test]
fn archive_handoff_is_protected_without_following_links() -> Result<()> {
    let path = format!("{BASE}/functions/{WORK}");
    let bucket = ok(BucketName::new("function-builds"));
    let upload = Change::Upload(rid(WORK), 1024, S3Address::VirtualHosted(bucket));
    let payload = r#"{"url":"https://function-builds.s3.fr-par.scw.cloud/archive.zip?part=1","headers":{"Content-Type":["application/zip"],"Content-Length":["1024"]}}"#;
    let observed = change(&upload).exchange(
        GetFunctionUploadURL::request(WORK, 1024)?,
        Method::Get,
        &format!("{path}/upload-url?content_length=1024"),
        None,
        payload,
    );
    let link = observed.data()?.get(UploadURL::URL)?.required()?;
    assert!(!format!("{link:?}").contains("archive.zip"));
    let _ = change(&Change::Download(rid(WORK), S3Address::Path(bucket))).exchange(
        GetFunctionDownloadURL::request(WORK)?,
        Method::Get,
        &format!("{path}/download-url"),
        None,
        r#"{"url":"https://s3.fr-par.scw.cloud/function-builds/code.zip","headers":{}}"#,
    );
    Ok(())
}
