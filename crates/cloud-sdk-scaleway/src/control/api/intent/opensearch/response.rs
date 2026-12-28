use super::*;
use crate::workflow::TaskState;
use cloud_sdk::async_resource::AsyncResourceStatus as State;
use db::Deployment as D;

pub(super) fn check(
    s: Subject<'_>,
    op: &str,
    data: &Value,
    v: &OpenSearchReview<'_>,
) -> Result<()> {
    credentials::unexpected_secrets(data)?;
    let (collection, key) = match op {
        db::ListDeployments::ID => ("deployments", "id"),
        db::ListVersions::ID => ("versions", "version"),
        db::ListNodeTypes::ID => ("node_types", "name"),
        db::ListUsers::ID => ("users", "username"),
        db::CreateDeployment::ID
        | db::UpdateDeployment::ID
        | db::GetDeployment::ID
        | db::DeleteDeployment::ID
        | db::UpgradeDeployment::ID => return deployment(s, data, v),
        db::CreateUser::ID | db::UpdateUser::ID => return credentials::user(s, data),
        db::DownloadDeploymentCertificateAuthority::ID => return credentials::certificate(s, data),
        db::CreateEndpoint::ID => {
            let Change::AddEndpoint(access) = v.change else {
                return Err(ContractError::Intent);
            };
            endpoint::check(s, data, required(s, "deployment_id")?, Some(&[access]))?;
            return endpoint::reconcile(
                v.current.ok_or(ContractError::Intent)?,
                core::slice::from_ref(data),
                true,
                false,
            );
        }
        // Empty HTTP 204 responses are handled by the shared decoder.
        _ => return Err(ContractError::Route),
    };
    if let Some(region) = data.get("region")? {
        equal(region, Region::FrPar.as_str())?;
    }
    if let (Some(expected), Some(parent)) = (v.deployment, data.get("deployment_id")?) {
        equal(parent, expected)?;
    }
    let rows = data.required(collection)?.array()?;
    distinct(rows, key, 100)?;
    for item in rows {
        match op {
            db::ListDeployments::ID => deployment(s, item, v)?,
            db::ListUsers::ID => credentials::user(s, item)?,
            _ => capacity::catalog(s, item, op == db::ListNodeTypes::ID)?,
        }
    }
    Ok(())
}

fn deployment(s: Subject<'_>, item: &Value, v: &OpenSearchReview<'_>) -> Result<()> {
    provenance(s, item, "deployments", "id", None)?;
    credentials::unexpected_secrets(item)?;
    let id = item.required("id")?;
    item.required("project_id")?.with_text(uuid)??;
    item.required("organization_id")?.with_text(uuid)??;
    if let Some(expected) = v.deployment {
        equal(id, expected)?;
    }
    let actual = item.required("name")?;
    actual.with_text(name)??;
    if let Some(Part::Text(expected)) = s.query("name") {
        if !actual.with_text(|name| name.contains(expected))? {
            return Err(ContractError::Scope);
        }
    } else if let Some(expected) = s.get("name") {
        echo(actual, expected)?;
    } else if let Change::Delete { name } = v.change {
        equal(actual, name)?;
    }
    let time = |key| -> Result<Option<Timestamp>> {
        let Some(value) = item.get(key)?.filter(|v| v.kind() != Json::Null) else {
            return Ok(None);
        };
        Ok(Some(value.with_text(Timestamp::parse)??))
    };
    if let (Some(start), Some(end)) = (time("created_at")?, time("updated_at")?)
        && end < start
    {
        return Err(ContractError::Value);
    }
    let status = item.required("status")?;
    status.with_text(|v| label(v, 64))??;
    let ready = status.with_text(|v| v == "ready")?;
    tags(s, item)?;
    resources(item, v, ready)?;
    let choices = match v.change {
        Change::Create { endpoints, .. } => Some(endpoints),
        _ => None,
    };
    let entries = match item.get("endpoints")? {
        Some(entries) => entries.array()?,
        None => &[],
    };
    distinct(entries, "id", 2)?;
    if ready && choices.is_some_and(|expected| entries.len() != expected.len()) {
        return Err(ContractError::Scope);
    }
    let mut previous = None;
    for entry in entries {
        let public = id.with_text(|id| endpoint::check(s, entry, id, choices))??;
        if previous == Some(public) {
            return Err(ContractError::Duplicate);
        }
        previous = Some(public);
    }
    if matches!(v.change, Change::Upgrade(_) | Change::Edit { .. }) {
        endpoint::reconcile(
            v.current.ok_or(ContractError::Intent)?,
            entries,
            false,
            ready,
        )?;
    }
    Ok(())
}

fn tags(s: Subject<'_>, item: &Value) -> Result<()> {
    let values = match item.get("tags")? {
        Some(values) => values.array()?,
        None => &[],
    };
    if values.len() > 50 {
        return Err(ContractError::Limit);
    }
    for (index, value) in values.iter().enumerate() {
        value.with_text(tag)??;
        for previous in values.iter().take(index) {
            if same(value, previous)? {
                return Err(ContractError::Duplicate);
            }
        }
    }
    if let Some(Part::Array(expected)) = s.get("tags") {
        let found = |part: &Part<'_>| values.iter().any(|value| echo(value, part).is_ok());
        let matched = if s.query("tags").is_some() {
            expected.iter().any(found)
        } else {
            expected.len() == values.len() && expected.iter().all(found)
        };
        if !matched {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

fn resources(item: &Value, review: &OpenSearchReview<'_>, ready: bool) -> Result<()> {
    let desired = match review.change {
        Change::Create { capacity, .. } | Change::Upgrade(capacity) => Some(capacity),
        _ => None,
    };
    let optional = |key| -> Result<Option<&Value>> {
        if ready {
            Ok(Some(item.required(key)?))
        } else {
            Ok(item.get(key)?)
        }
    };
    if let Some(node) = optional("node_type")? {
        node.with_text(name)??;
        if let Some(expected) = desired {
            equal(node, expected.node_type)?;
        }
    }
    if let Some(version) = optional("version")? {
        version.with_text(|v| label(v, 64))??;
        if let Some(expected) = desired {
            equal(version, expected.version)?;
        }
    }
    let count = item.get("node_count")?.map(Value::unsigned).transpose()?;
    let legacy = item.get("node_amount")?.map(Value::unsigned).transpose()?;
    if let (Some(a), Some(b)) = (count, legacy)
        && a != b
    {
        return Err(ContractError::Combination);
    }
    let count = count.or(legacy);
    if ready && count.is_none() {
        return Err(ContractError::Missing);
    }
    let mut bytes = None;
    if let Some(volume) = optional("volume")? {
        let kind = volume.required("type")?;
        kind.with_text(|v| label(v, 64))??;
        if let Some(expected) = desired {
            equal(kind, expected.storage)?;
        }
        bytes = Some(validation::unsigned(volume.required("size_bytes")?)?);
    }
    if ready && (bytes == Some(0) || count == Some(0)) {
        return Err(ContractError::Value);
    }
    if let (Some(n), Some(size)) = (count, bytes) {
        size.checked_mul(n).ok_or(ContractError::Limit)?;
    }
    if let Some(target) = desired {
        let compatible = |seen: Option<u64>, goal: u64, prior: u64| {
            seen.is_none_or(|value| value == goal || !ready && (prior..=goal).contains(&value))
        };
        let (old_count, old_size) = if let Change::Upgrade(_) = review.change {
            let previous = review.current.ok_or(ContractError::Intent)?;
            let volume = previous.get(D::VOLUME)?.required()?;
            (
                u64::from(capacity::observed_count(previous)?),
                volume.get(db::Volume::SIZE_BYTES)?.required()?,
            )
        } else {
            (0, 0)
        };
        if !compatible(count, u64::from(target.nodes), old_count)
            || !compatible(bytes, target.bytes_per_node, old_size)
        {
            return Err(ContractError::Scope);
        }
    }
    Ok(())
}

impl View<'_, D> {
    /// Observe provisioning for a caller-bounded waiter. A ready deployment
    /// with no usable services is unresolved. Separately verify exact goals,
    /// endpoints, identity and trust; this is not the engine's cluster health.
    pub fn opensearch_state(&self) -> Result<TaskState> {
        let state = self.get(D::STATUS)?.required()?.inspect(|s| match s {
            "creating" | "initializing" | "upgrading" => TaskState::Known(State::Running),
            "error" => TaskState::Known(State::Failed),
            "ready" => TaskState::Known(State::Succeeded),
            _ => TaskState::Unknown,
        })?;
        if state == TaskState::Known(State::Succeeded) {
            let version = self.get(D::VERSION)?.required()?;
            let volume = self.get(D::VOLUME)?.required()?;
            if !version.inspect(|v| capacity::version(v).is_ok())?
                || !volume
                    .get(db::Volume::TYPE_)?
                    .required()?
                    .inspect(|v| matches!(v, "sbs_5k" | "sbs_15k"))?
            {
                return Ok(TaskState::Unknown);
            }
            let Presence::Value(endpoints) = self.get(D::ENDPOINTS)? else {
                return Ok(TaskState::Unknown);
            };
            if endpoints.is_empty() {
                return Ok(TaskState::Unknown);
            }
            for endpoint in endpoints.iter() {
                if !matches!(endpoint?.get(db::Endpoint::SERVICES)?,Presence::Value(values) if !values.is_empty())
                {
                    return Ok(TaskState::Unknown);
                }
            }
        }
        Ok(state)
    }

    pub(super) fn provisioned(&self) -> Result<()> {
        confirm(self.opensearch_state()? == TaskState::Known(State::Succeeded))
    }
}
