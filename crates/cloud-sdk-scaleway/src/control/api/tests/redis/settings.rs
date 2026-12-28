use super::*;

fn entry<'a>(name: &'a str, value: &'a str) -> Result<Record<'a, ClusterSettingInput>> {
    ClusterSettingInput::object()?
        .with(ClusterSettingInput::NAME, name)?
        .with(ClusterSettingInput::VALUE, value)
}

#[test]
fn settings_add_set_and_remove_use_version_specific_descriptors() -> Result<()> {
    let old = read(&cluster())?;
    let catalog = versions()?;
    let path = format!("{BASE}/clusters/{ID}/settings");
    let new = entry("appendonly", "yes")?;
    let entries = [&new];
    let request = AddClusterSettings::request(ID, &entries)?;
    let base = RedisReview::for_cluster::<AddClusterSettings>(&old);
    approved(&base).rejects(&request, ContractError::Intent);
    let add = base.versions(&catalog);
    approved(&add).rejects(&request, ContractError::Intent);
    let _ = approved(&add.effects(&[DataLoss])).exchange(
        request,
        Method::Post,
        &path,
        Some(r#"{"settings":[{"value":"yes","name":"appendonly"}]}"#),
        &format!(r#"{{"settings":[{CURRENT},{{"value":"yes","name":"appendonly"}}]}}"#),
    );

    let replacement = entry("timeout", "3600")?;
    let set = RedisReview::for_cluster::<SetClusterSettings>(&old)
        .versions(&catalog)
        .effects(&[ReplaceSettings]);
    let body = r#"{"settings":[{"value":"3600","name":"timeout"}]}"#;
    let _ = approved(&set).exchange(
        SetClusterSettings::request(ID, &[&replacement])?,
        Method::Put,
        &path,
        Some(body),
        body,
    );

    let delete = RedisReview::for_cluster::<DeleteClusterSetting>(&old).versions(&catalog);
    let _ = approved(&delete).exchange(
        DeleteClusterSetting::request(ID, "timeout")?,
        Method::Delete,
        &format!("{path}/timeout"),
        None,
        &cluster().replace(CURRENT, ""),
    );
    Ok(())
}

#[test]
fn setting_boundaries_immutable_keys_and_ambiguous_values_are_checked() -> Result<()> {
    use ContractError::{
        Combination, Duplicate, Intent as Denied, Limit, Missing, Scope, Value as Invalid,
    };
    let prior = read(&cluster())?;
    let catalog = versions()?;
    let set = RedisReview::for_cluster::<SetClusterSettings>(&prior)
        .versions(&catalog)
        .effects(&[ReplaceSettings]);
    let cx = approved(&set);
    cx.rejects(
        &SetClusterSettings::request(ID, &[&entry("timeout", "-1")?])?,
        Limit,
    );
    cx.rejects(
        &SetClusterSettings::request(ID, &[&entry("timeout", "86401")?])?,
        Limit,
    );
    cx.rejects(
        &SetClusterSettings::request(ID, &[&entry("appendonly", "guess")?])?,
        Invalid,
    );
    cx.rejects(
        &SetClusterSettings::request(ID, &[&entry("initialization-only", "1")?])?,
        Combination,
    );
    let missing = ClusterSettingInput::object()?.with(ClusterSettingInput::NAME, "timeout")?;
    cx.rejects(&SetClusterSettings::request(ID, &[&missing])?, Missing);
    let equal = entry("timeout", "0")?;
    cx.rejects(
        &SetClusterSettings::request(ID, &[&equal, &equal])?,
        Duplicate,
    );
    let init = read(&cluster().replace("timeout", "initialization-only"))?;
    let replacement = RedisReview::for_cluster::<SetClusterSettings>(&init)
        .versions(&catalog)
        .effects(&[ReplaceSettings]);
    approved(&replacement).rejects(&SetClusterSettings::request(ID, &[&equal])?, Combination);
    let delete = RedisReview::for_cluster::<DeleteClusterSetting>(&prior).versions(&catalog);
    approved(&delete).rejects(&DeleteClusterSetting::request(ID, "appendonly")?, Scope);
    approved(&delete).rejects(&DeleteClusterSetting::request(ID, "../other")?, Invalid);
    let add = RedisReview::for_cluster::<AddClusterSettings>(&prior).versions(&catalog);
    approved(&add).rejects(&AddClusterSettings::request(ID, &[&equal])?, Duplicate);
    let policy = entry("maxmemory-policy", "allkeys-lru")?;
    let entries = [&policy];
    let request = SetClusterSettings::request(ID, &entries)?;
    approved(&set.effects(&[ReplaceSettings, DataLoss])).rejects(&request, Denied);
    approved(&set.effects(&[ReplaceSettings, CheckedConstraints])).rejects(&request, Denied);
    let full = set.effects(&[ReplaceSettings, CheckedConstraints, DataLoss]);
    let body = r#"{"settings":[{"value":"allkeys-lru","name":"maxmemory-policy"}]}"#;
    let _ = approved(&full).exchange(
        request,
        Method::Put,
        &format!("{BASE}/clusters/{ID}/settings"),
        Some(body),
        body,
    );
    Ok(())
}
