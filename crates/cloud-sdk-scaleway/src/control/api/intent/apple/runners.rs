use super::*;
use crate::endpoint::ReturnedUrl;
use apple_silicon::v1alpha1::api::Runner;

pub(super) fn protected(value: &str) -> Result<()> {
    if value.is_empty() || value.contains(char::is_control) || value.len() > 16_384 {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn url(value: &str) -> Result<()> {
    if value.contains(['?', '#', '%', '\\']) || value.split('/').any(|p| matches!(p, "." | "..")) {
        return Err(ContractError::Value);
    }
    ReturnedUrl::new(value)
        .map(|_| ())
        .map_err(|_| ContractError::Value)
}

pub(super) fn request(s: Subject<'_>, action: &str, review: &AppleReview<'_>) -> Result<()> {
    if matches!(action, "DeleteRunner" | "UpdateRunner") {
        let current = review.runner.ok_or(ContractError::Intent)?.data()?;
        same(current.get(Runner::ID)?.required()?, text(s, "runner_id")?)?;
        same(current.get(Runner::ZONE)?.required()?, zone(s)?.as_str())?;
        if !current
            .get(Runner::STATUS)?
            .required()?
            .inspect(|state| matches!(state, "enabled" | "disabled" | "error"))?
        {
            return Err(ContractError::Intent);
        }
        review.require(Effect::ReplaceRunners)?;
    }
    match action {
        "DeleteRunner" => Ok(()),
        "CreateRunner" | "UpdateRunner" => {
            let config = object(
                s.get("runner_configuration")
                    .ok_or(ContractError::Missing)?,
            )?;
            input_config(config, review, false)
        }
        "UpdateRunnerConfigurationStatus" => {
            review.require(Effect::LocalConfiguration)?;
            if !s.intent.sensitive {
                return Err(ContractError::Intent);
            }
            let Some(Part::Map(errors)) = s.get("runner_errors") else {
                return Err(ContractError::Missing);
            };
            let ids = review.runners.ok_or(ContractError::Intent)?;
            if errors.len() > 128 {
                return Err(ContractError::Limit);
            }
            if errors.len() != ids.len() {
                return Err(ContractError::Intent);
            }
            for (key, value) in errors {
                id(key)?;
                if !ids.contains(key) {
                    return Err(ContractError::Intent);
                }
                protected(value.text()?)?;
            }
            Ok(())
        }
        _ => Err(ContractError::Route),
    }
}

fn input_config(config: &[Assigned<'_>], review: &AppleReview<'_>, legacy: bool) -> Result<()> {
    name(required(config, "name")?)?;
    let provider = required(config, "provider")?;
    let branch = match provider {
        "github" => "github_configuration",
        "gitlab" => "gitlab_configuration",
        _ => return Err(ContractError::Value),
    };
    let settings = if legacy {
        if let Some(action) = body(config, "action")
            && action.text()? != "add"
        {
            return Err(ContractError::Combination);
        }
        if let Some(value) = body(config, "id") {
            id(value.text()?)?;
        }
        if matches!(body(config, "download_runner"), Some(Part::Bool(true))) {
            review.require(Effect::DownloadRunner)?;
        }
        config
    } else {
        if config.iter().any(|f| matches!(f.part, Part::Null)) {
            return Err(ContractError::Value);
        }
        object(body(config, branch).ok_or(ContractError::Combination)?)?
    };
    let target = required(settings, "url")?;
    url(target)?;
    if review.destination != Some((provider, target)) {
        return Err(ContractError::Intent);
    }
    protected(required(settings, "token")?)?;
    if let Some(Part::Array(labels)) = body(settings, "labels") {
        if labels.len() > 128 {
            return Err(ContractError::Limit);
        }
        for (i, label) in labels.iter().enumerate() {
            let v = label.text()?;
            name(v)?;
            if labels.iter().take(i).any(|p| p.text() == Ok(v)) {
                return Err(ContractError::Duplicate);
            }
        }
    }
    Ok(())
}

fn assignments(s: Subject<'_>) -> Result<Option<&[Part<'_>]>> {
    let Some(applied) = s.get("applied_runner_configurations") else {
        return Ok(None);
    };
    match body(object(applied)?, "runner_configuration_ids") {
        Some(Part::Array(ids)) => Ok(Some(ids)),
        _ => Err(ContractError::Missing),
    }
}

pub(super) fn applied(s: Subject<'_>, review: &AppleReview<'_>) -> Result<()> {
    let ids = assignments(s)?;
    if let Some(inline) = s.get("runner_configuration") {
        if ids.is_some() {
            return Err(ContractError::Combination);
        }
        input_config(object(inline)?, review, true)?;
    }
    if let Some(ids) = ids {
        validate_ids(ids)?;
        if s.path("server_id").is_some() {
            review.require(Effect::ReplaceRunners)?;
        }
        let expected = review.runners.ok_or(ContractError::Intent)?;
        if ids.len() != expected.len()
            || !ids
                .iter()
                .all(|v| v.text().is_ok_and(|id| expected.contains(&id)))
        {
            return Err(ContractError::Intent);
        }
    }
    Ok(())
}

pub(super) fn verify_applied(s: Subject<'_>, data: &Value) -> Result<()> {
    if let Some(ids) = assignments(s)? {
        let applied = data.required("applied_runner_configuration_ids")?.array()?;
        if applied.len() != ids.len()
            || !applied
                .iter()
                .all(|v| ids.iter().any(|arg| echo(v, arg).is_ok()))
        {
            return Err(ContractError::Scope);
        }
    }
    if let Some(legacy) = s.get("runner_configuration")
        && let Some(config) = data.get("runner_configuration")?
    {
        let request = object(legacy)?;
        for field in ["provider", "url", "name"] {
            equal(config.required(field)?, required(request, field)?)?;
        }
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, action: &str, data: &Value) -> Result<()> {
    match action {
        "UpdateRunnerConfigurationStatus" => {
            // An error object under HTTP 200 must not become an acknowledgement.
            let mut empty = true;
            data.visit_fields(|_, _| {
                empty = false;
                Ok(())
            })?;
            empty.then_some(()).ok_or(ContractError::Combination)
        }
        "GetUserConfiguration" => {
            if let Some(password) = data.get("vnc_password")? {
                password.with_text(protected)??;
            }
            if let Some(keys) = data.get("ssh_keys")? {
                let list = keys.array()?;
                unique(list, None, 128)?;
                for key in list {
                    key.with_text(protected)??;
                }
            }
            if let Some(configs) = data.get("runner_configurations")? {
                let list = configs.array()?;
                if list.len() > 128 {
                    return Err(ContractError::Limit);
                }
                for config in list {
                    legacy(config)?;
                }
            }
            if ["vnc_password", "ssh_keys", "runner_configurations"]
                .iter()
                .all(|field| data.get(field).is_ok_and(|v| v.is_none()))
            {
                return Err(ContractError::Missing);
            }
            Ok(())
        }
        "ListRunners" => {
            let entries = data.required("runners")?.array()?;
            unique(entries, Some("id"), 100)?;
            for item in entries {
                runner(s, item)?;
            }
            Ok(())
        }
        "GetRunner" | "UpdateRunner" | "CreateRunner" => runner(s, data),
        _ => Err(ContractError::Route),
    }
}

fn runner(s: Subject<'_>, v: &Value) -> Result<()> {
    check_account(s.account(), v)?;
    zonal(s, v, "runners")?;
    if let Some(key) = s.path("runner_id") {
        echo(v.required("id")?, key)?;
    }
    v.required("status")?.with_text(name)??;
    let config = v.required("configuration")?;
    config.required("name")?.with_text(name)??;
    let provider = config.required("provider")?;
    let github = optional(config, "github_configuration")?;
    let gitlab = optional(config, "gitlab_configuration")?;
    if provider.with_text(|provider| match provider {
        "github" => github.is_none() || gitlab.is_some(),
        "gitlab" => gitlab.is_none() || github.is_some(),
        _ => true,
    })? {
        return Err(ContractError::Combination);
    }
    if let Some(settings) = github.or(gitlab) {
        settings.required("url")?.with_text(url)??;
        labels(settings)?;
        if let Some(token) = settings.get("token")? {
            token.with_text(|v| if v.is_empty() { Ok(()) } else { protected(v) })??;
        }
    }
    if let Some(request) = s.get("runner_configuration") {
        let expected = object(request)?;
        equal(config.required("name")?, required(expected, "name")?)?;
        let kind = required(expected, "provider")?;
        equal(provider, kind)?;
        let branch = if kind == "github" {
            "github_configuration"
        } else {
            "gitlab_configuration"
        };
        let settings = object(body(expected, branch).ok_or(ContractError::Missing)?)?;
        equal(
            config.required(branch)?.required("url")?,
            required(settings, "url")?,
        )?;
    }
    Ok(())
}

fn labels(config: &Value) -> Result<()> {
    if let Some(labels) = config.get("labels")? {
        let list = labels.array()?;
        unique(list, None, 128)?;
        for value in list {
            value.with_text(name)??;
        }
    }
    Ok(())
}

pub(super) fn legacy(config: &Value) -> Result<()> {
    // The provider can return an empty configuration when no runner is installed.
    labels(config)?;
    if let Some(token) = config.get("token")? {
        token.with_text(|v| if v.is_empty() { Ok(()) } else { protected(v) })??;
    }
    if let Some(value) = config.get("id")? {
        value.with_text(|v| if v.is_empty() { Ok(()) } else { id(v) })??;
    }
    if let Some(value) = config.get("url")? {
        value.with_text(|v| if v.is_empty() { Ok(()) } else { url(v) })??;
    }
    Ok(())
}
