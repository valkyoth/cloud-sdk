use super::*;
use crate::workflow::TaskState;
use cloud_sdk::async_resource::AsyncResourceStatus as State;
use mq::Deployment as D;

pub(super) fn check(s: Subject<'_>, op: &str, data: &Value, v: &RabbitMqReview<'_>) -> Result<()> {
    credentials::unexpected_secrets(data)?;
    let (collection, key) = match op {
        mq::ListDeployments::ID => ("deployments", "id"),
        mq::ListVersions::ID => ("versions", "version"),
        mq::ListNodeTypes::ID => ("node_types", "name"),
        mq::ListUsers::ID => ("users", "username"),
        mq::CreateDeployment::ID
        | mq::UpdateDeployment::ID
        | mq::GetDeployment::ID
        | mq::DeleteDeployment::ID
        | mq::UpgradeDeployment::ID => return deployment(s, data, v),
        mq::CreateUser::ID | mq::UpdateUser::ID => return credentials::user(s, data),
        mq::DownloadDeploymentCertificateAuthority::ID => return credentials::certificate(s, data),
        mq::CreateEndpoint::ID => {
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
    if !rows.is_empty()
        && let (Some(page), Some(size)) = (s.query("page"), s.query("page_size"))
    {
        let size = size.integer()?;
        let count = i128::try_from(rows.len()).map_err(|_| ContractError::Limit)?;
        let end = page
            .integer()?
            .checked_sub(1)
            .and_then(|index| index.checked_mul(size))
            .and_then(|start| start.checked_add(count))
            .ok_or(ContractError::Limit)?;
        if end > i128::from(validation::unsigned(data.required("total_count")?)?) {
            return Err(ContractError::Value);
        }
    }
    for item in rows {
        match op {
            mq::ListDeployments::ID => deployment(s, item, v)?,
            mq::ListUsers::ID => credentials::user(s, item)?,
            _ => capacity::catalog(s, item, op == mq::ListNodeTypes::ID)?,
        }
    }
    Ok(())
}

fn deployment(s: Subject<'_>, item: &Value, v: &RabbitMqReview<'_>) -> Result<()> {
    provenance(s, item, "deployments", "id", None)?;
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
    } else if matches!(v.change, Change::Upgrade(_) | Change::Edit { .. }) {
        v.current
            .ok_or(ContractError::Intent)?
            .get(D::NAME)?
            .required()?
            .inspect(|v| equal(actual, v))??;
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
    tags(s, item, v)?;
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

fn tags(s: Subject<'_>, item: &Value, review: &RabbitMqReview<'_>) -> Result<()> {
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
    } else if matches!(review.change, Change::Create { .. }) && !values.is_empty() {
        return Err(ContractError::Scope);
    } else if matches!(review.change, Change::Upgrade(_) | Change::Edit { .. }) {
        let current = review.current.ok_or(ContractError::Intent)?;
        match current.get(D::TAGS)? {
            Presence::Value(before) if before.len() == values.len() => {
                for tag in before.iter() {
                    if !tag?.inspect(|t| values.iter().any(|value| equal(value, t).is_ok()))? {
                        return Err(ContractError::Scope);
                    }
                }
            }
            Presence::Absent if values.is_empty() => {}
            _ => return Err(ContractError::Scope),
        }
    }
    Ok(())
}

fn resources(item: &Value, review: &RabbitMqReview<'_>, ready: bool) -> Result<()> {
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
    if item.get("node_amount")?.is_some() {
        // The example spelling is not an alias in MessageQ v1alpha1.
        return Err(ContractError::Combination);
    }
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
    if let Change::Edit { .. } = review.change {
        let current = review.current.ok_or(ContractError::Intent)?;
        if let Some(node) = item.get("node_type")? {
            current
                .get(D::NODE_TYPE)?
                .required()?
                .inspect(|v| equal(node, v))??;
        }
        if let Some(version) = item.get("version")? {
            current
                .get(D::VERSION)?
                .required()?
                .inspect(|v| equal(version, v))??;
        }
        if let Some(volume) = item.get("volume")? {
            let previous = current.get(D::VOLUME)?.required()?;
            previous
                .get(mq::Volume::TYPE_)?
                .required()?
                .inspect(|v| equal(volume.required("type")?, v))??;
            if bytes != Some(previous.get(mq::Volume::SIZE_BYTES)?.required()?) {
                return Err(ContractError::Scope);
            }
        }
        if let Some(count) = count
            && count != u64::from(current.get(D::NODE_COUNT)?.required()?)
        {
            return Err(ContractError::Scope);
        }
    }
    if let Some(target) = desired {
        let compatible = |seen: Option<u64>, goal: u64, prior: u64| {
            seen.is_none_or(|value| value == goal || !ready && (prior..=goal).contains(&value))
        };
        let (old_count, old_size) = if let Change::Upgrade(_) = review.change {
            let previous = review.current.ok_or(ContractError::Intent)?;
            let volume = previous.get(D::VOLUME)?.required()?;
            (
                u64::from(previous.get(D::NODE_COUNT)?.required()?),
                volume.get(mq::Volume::SIZE_BYTES)?.required()?,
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
    pub fn rabbitmq_state(&self) -> Result<TaskState> {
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
                    .get(mq::Volume::TYPE_)?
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
                if !endpoint::has_broker(&endpoint?)? {
                    return Ok(TaskState::Unknown);
                }
            }
        }
        Ok(state)
    }

    pub(super) fn provisioned(&self) -> Result<()> {
        confirm(self.rabbitmq_state()? == TaskState::Known(State::Succeeded))
    }
}
