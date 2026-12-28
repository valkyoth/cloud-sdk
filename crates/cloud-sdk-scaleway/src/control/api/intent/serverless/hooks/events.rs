use super::*;

pub(super) fn check(s: Subject<'_>, review: Events<'_>) -> Result<()> {
    choice(s, &["scw_sqs_config", "scw_nats_config"])?;
    let (row, location) = match review {
        Events::Queue(queue, location) => {
            let item = nested(s, "scw_sqs_config")?;
            self::queue(required(item, "queue")?)?;
            confirm(required(item, "queue")? == queue)?;
            required(item, "mnq_project_id")?;
            (item, location)
        }
        Events::Subject(subject, account, location) => {
            let item = nested(s, "scw_nats_config")?;
            self::subject(required(item, "subject")?)?;
            confirm(required(item, "subject")? == subject)?;
            target(item, "mnq_nats_account_id", account)?;
            (item, location)
        }
    };
    if let Some(project) = optional(row, "mnq_project_id")? {
        scope(Some(project) == s.account().project().map(ProjectId::as_str))?;
    }
    valid(matches!(location, Region::FrPar | Region::NlAms))?;
    confirm(required(row, "mnq_region")? == location.as_str())
}

pub(in super::super) fn queue(value: &str) -> Result<()> {
    text(value, 80)?;
    let stem = value.strip_suffix(".fifo").unwrap_or(value);
    valid(
        !stem.is_empty()
            && stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
    )
}
pub(in super::super) fn subject(value: &str) -> Result<()> {
    text(value, 255)?;
    valid(value.split('.').all(|segment| {
        !segment.is_empty()
            && segment
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    }))
}

pub(super) fn result(s: Subject<'_>, data: &Value, workload: &str) -> Result<()> {
    result::entity(s, data, "trigger_id", "triggers")?;
    result::state(data)?;
    result::name_field(s, data)?;
    result::parent(s, data, workload)?;
    choice_fields(data, "scw_sqs_config", "scw_nats_config")?;
    let (field, input) = if let Some(config) = result::present(data, "scw_sqs_config")? {
        config.required("queue")?.with_text(queue)??;
        ("scw_sqs_config", "scw_sqs")
    } else {
        let config = data.required("scw_nats_config")?;
        config.required("subject")?.with_text(subject)??;
        config.required("mnq_nats_account_id")?.with_text(id)??;
        ("scw_nats_config", "scw_nats")
    };
    equal(data.required("input_type")?, input)?;
    let config = data.required(field)?;
    equal(
        config.required("mnq_project_id")?,
        s.account().project().ok_or(ContractError::Scope)?.as_str(),
    )?;
    valid(
        config
            .required("mnq_region")?
            .with_text(|v| matches!(v, "fr-par" | "nl-ams"))?,
    )?;
    if let Some(v) = result::present(config, "mnq_credential_id")? {
        v.with_text(id)??;
    }
    for key in ["scw_sqs_config", "scw_nats_config"] {
        if s.get(key).is_some() {
            scope(key == field)?;
            let requested = nested(s, key)?;
            for name in ["queue", "subject", "mnq_nats_account_id", "mnq_region"] {
                result::returned(requested, config, name)?;
            }
        }
    }
    Ok(())
}
