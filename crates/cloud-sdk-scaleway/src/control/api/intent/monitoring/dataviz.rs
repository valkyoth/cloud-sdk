use super::*;
use Action::*;
use d::Deployment as D;

mod access;
mod capacity;
mod deployments;
mod endpoints;
pub use endpoints::Service;

fn current(s: Subject<'_>, v: &View<'_, D>, op: &str) -> Result<()> {
    observed(v.get(D::PROJECT_ID)?, project(s)?)?;
    if let Some(org) = s.account().organization() {
        observed(v.get(D::ORGANIZATION_ID)?, org.as_str())?;
    }
    observed(v.get(D::REGION)?, region(s)?.as_str())?;
    if op != "DeleteEndpoint" {
        observed(v.get(D::ID)?, required(s, "deployment_id")?)?;
    }
    if !matches!(
        op,
        "ListUsers"
            | "ListCertificates"
            | "GetCertificate"
            | "DownloadDeploymentCertificateAuthority"
    ) {
        let status = v.get(D::STATUS)?.required()?;
        consent(status.inspect(|x| x == "ready" || op == "DeleteDeployment" && x == "error")?)?;
    }
    Ok(())
}

pub(super) fn request(s: Subject<'_>, op: &str, a: Action<'_>) -> Result<()> {
    match (op, a) {
        ("ListVersions" | "ListNodeTypes", Inspect) => Ok(()),
        ("ListDeployments", Inspect) => {
            bind(s, "project_id", project(s)?)?;
            if s.get("tags").is_some() {
                valid(!items(s, "tags")?.is_empty())?;
            }
            Ok(())
        }
        ("GetDeployment", Get(id)) => bind(s, "deployment_id", id.as_str()),
        ("CreateDeployment", Deploy(p)) => capacity::create(s, p),
        (_, Deployment(v, c)) => {
            current(s, v, op)?;
            match (op, c) {
                ("DeleteDeployment", Change::Destroy) => Ok(()),
                ("UpdateDeployment", Change::Metadata(name, tags)) => {
                    consent(text(s, "name")? == name && s.get("tags").is_some() == tags.is_some())?;
                    if let Some(tags) = tags {
                        selection(items(s, "tags")?, tags)?;
                    }
                    Ok(())
                }
                ("UpgradeDeployment", Change::Nodes(count)) => {
                    capacity::nodes(count)?;
                    consent(
                        number(s, "node_count")? == Some(u64::from(count))
                            && v.get(D::NODE_COUNT)?.required()? != count,
                    )
                }
                ("UpgradeDeployment", Change::Grow(bytes, offer)) => {
                    capacity::grow(s, v, bytes, offer)
                }
                ("CreateEndpoint", Change::AddEndpoint(e)) => endpoints::add(s, v, e),
                ("DeleteEndpoint", Change::RemoveEndpoint(id, last)) => {
                    endpoints::remove(s, v, id, last)
                }
                ("ListUsers" | "ListCertificates", Change::Inventory)
                | ("DownloadDeploymentCertificateAuthority", Change::Authority) => Ok(()),
                ("CreateUser" | "UpdateUser" | "DeleteUser", Change::User(name)) => {
                    access::username(name)?;
                    bind(s, "username", name)?;
                    if op != "DeleteUser" {
                        access::password(required(s, "password")?)?;
                    }
                    Ok(())
                }
                ("GetCertificate" | "DeleteCertificate", Change::Certificate(id)) => {
                    bind(s, "certificate_id", id.as_str())
                }
                ("CreateCertificate", Change::Trust(name, pem)) => {
                    bind(s, "name", name)?;
                    bind(s, "content", pem)?;
                    access::pem(pem)
                }
                _ => Err(ContractError::Intent),
            }
        }
        _ => Err(ContractError::Intent),
    }
}

pub(super) fn response(s: Subject<'_>, op: &str, v: &Value, a: Action<'_>) -> Result<()> {
    match op {
        "ListVersions" => each(v, "versions", "version", 100, |x| capacity::version(s, x)),
        "ListNodeTypes" => each(v, "node_types", "name", 100, |x| capacity::node(s, x)),
        "ListDeployments" => each(v, "deployments", "id", 100, |x| {
            deployments::check(s, op, x, a)
        }),
        "CreateDeployment" | "GetDeployment" | "UpdateDeployment" | "UpgradeDeployment"
        | "DeleteDeployment" => deployments::check(s, op, v, a),
        "CreateEndpoint" => {
            let Deployment(old, Change::AddEndpoint(e)) = a else {
                return Err(ContractError::Intent);
            };
            endpoints::check(s, v, Some(&[e]))?;
            let id = v.required("id")?;
            for entry in old.get(D::ENDPOINTS)?.required()?.iter() {
                entry?
                    .get(d::Endpoint::ID)?
                    .required()?
                    .inspect(|x| same(!id.with_text(|new| new == x)?))??;
            }
            Ok(())
        }
        "ListUsers" => each(v, "users", "username", 100, |x| access::user(s, x)),
        "CreateUser" | "UpdateUser" => access::user(s, v),
        "ListCertificates" => each(v, "certificates", "id", 100, |x| access::certificate(s, x)),
        "GetCertificate" | "CreateCertificate" => access::certificate(s, v),
        "DownloadDeploymentCertificateAuthority" => access::authority(s, v),
        _ => Err(ContractError::Route),
    }
}
