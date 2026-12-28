use super::*;

const TARGET: Target<'_> = Target {
    path: "/events",
    method: "post",
};
const SCHEDULE: TriggerSource<'_> = TriggerSource::Cron("15 9 * * *", "Europe/Paris");
const CRON: &str = r#""cron_config":{"schedule":"15 9 * * *","timezone":"Europe/Paris","body":"{}","headers":{"Content-Type":"application/json"}}"#;
const DEST: &str = r#""destination_config":{"http_path":"/events","http_method":"post"}"#;

fn create(source: TriggerSource<'_>) -> Change<'_> {
    Change::Container(ContainerChange::CreateTrigger(
        rid(WORK),
        "event",
        TARGET,
        source,
    ))
}

fn output(kind: &str, config: &str) -> String {
    format!(
        r#"{{"id":"{LINK}","container_id":"{WORK}","name":"event","source_type":"{kind}","status":"ready",{DEST},{config}}}"#
    )
}

#[test]
fn http_destination_and_exact_recurring_source() -> Result<()> {
    let path = format!("{BASE}/triggers/{LINK}");
    let dest = CreateTriggerRequestDestinationConfig::object("/events", "post")?;
    let cron = CreateTriggerRequestCronConfig::object("15 9 * * *", "Europe/Paris")?
        .with(CreateTriggerRequestCronConfig::BODY, "{}")?
        .with(
            CreateTriggerRequestCronConfig::HEADERS,
            &[("Content-Type", "application/json")],
        )?;
    let request =
        CreateTrigger::request(WORK, "event", &dest)?.with(CreateTrigger::CRON_CONFIG, &cron)?;
    let out = output("cron", CRON);
    let _ = change(&create(SCHEDULE)).exchange(
        request,
        Method::Post,
        &format!("{BASE}/triggers"),
        Some(&format!(
            r#"{{"container_id":"{WORK}","name":"event",{DEST},{CRON}}}"#
        )),
        &out,
    );
    let _ = read().exchange(GetTrigger::request(LINK)?, Method::Get, &path, None, &out);
    let _ = read().exchange(
        ListTriggers::request()?
            .with(ListTriggers::PROJECT_ID, PROJECT)?
            .with(ListTriggers::CONTAINER_ID, WORK)?
            .with(ListTriggers::TRIGGER_TYPE, "cron")?,
        Method::Get,
        &format!("{BASE}/triggers?project_id={PROJECT}&container_id={WORK}&trigger_type=cron"),
        None,
        &page("triggers", &out),
    );
    let evidence = Change::Container(ContainerChange::UpdateTrigger(
        rid(LINK),
        rid(WORK),
        TARGET,
        SCHEDULE,
    ));
    let update = UpdateTrigger::request(LINK)?.with(UpdateTrigger::NAME, "again")?;
    let updated = out.replace(r#""event""#, r#""again""#);
    invalid(
        change(&evidence),
        &update,
        &updated.replace(WORK, OTHER),
        ContractError::Scope,
    );
    invalid(
        change(&evidence),
        &update,
        &updated.replace("/events", "/other"),
        ContractError::Scope,
    );
    let _ = change(&evidence).exchange(
        update,
        Method::Patch,
        &path,
        Some(r#"{"name":"again"}"#),
        &updated,
    );
    let _ = change(&Change::DeleteTrigger(rid(LINK))).exchange(
        DeleteTrigger::request(LINK)?,
        Method::Delete,
        &path,
        None,
        &out.replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn reject_forwarding_or_unreviewed_events() -> Result<()> {
    let dest = CreateTriggerRequestDestinationConfig::object("/events", "post")?;
    for header in ["Host", "Authorization", "Cookie", "Connection"] {
        let headers = [(header, "ignored")];
        let cron = CreateTriggerRequestCronConfig::object("15 9 * * *", "Europe/Paris")?
            .with(CreateTriggerRequestCronConfig::HEADERS, &headers)?;
        change(&create(SCHEDULE)).rejects(
            &CreateTrigger::request(WORK, "event", &dest)?
                .with(CreateTrigger::CRON_CONFIG, &cron)?,
            ContractError::Value,
        );
    }
    let evidence = Change::Container(ContainerChange::UpdateTrigger(
        rid(LINK),
        rid(WORK),
        TARGET,
        SCHEDULE,
    ));
    let row = UpdateTriggerRequestNATSConfig::object()?
        .with(UpdateTriggerRequestNATSConfig::SUBJECT, "other")?;
    change(&evidence).rejects(
        &UpdateTrigger::request(LINK)?.with(UpdateTrigger::NATS_CONFIG, &row)?,
        ContractError::Intent,
    );
    let item = GetTrigger::request(LINK)?;
    let reply = output("cron", CRON);
    for value in ["//service", "/a/../b", "/a%2fb", "/a?k=x"] {
        invalid(
            read(),
            &item,
            &reply.replace("/events", value),
            ContractError::Value,
        );
    }
    invalid(
        read(),
        &item,
        &reply.replace("Europe/Paris", "../Paris"),
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn sqs_region_origin_project_and_queue() -> Result<()> {
    let base = "https://sqs.mnq.fr-par.scaleway.com";
    let queue = format!("{base}/project-{PROJECT}/jobs");
    let evidence = create(TriggerSource::Sqs("jobs", Region::FrPar));
    let dest = CreateTriggerRequestDestinationConfig::object("/events", "post")?;
    let cfg = CreateTriggerRequestSQSConfig::object("fr-par", base, "example", "inert", &queue)?;
    let input =
        CreateTrigger::request(WORK, "event", &dest)?.with(CreateTrigger::SQS_CONFIG, &cfg)?;
    assert!(!format!("{input:?}").contains("inert"));
    let fields = format!(
        r#""sqs_config":{{"region":"fr-par","endpoint":"{base}","access_key_id":"example","secret_access_key":"inert","queue_url":"{queue}"}}"#
    );
    let response = output(
        "sqs",
        &fields.replace(r#""secret_access_key":"inert","#, ""),
    );
    invalid(
        change(&evidence),
        &input,
        &response.replace(PROJECT, NS),
        ContractError::Scope,
    );
    invalid(
        change(&evidence),
        &input,
        &output("sqs", &fields),
        ContractError::Value,
    );
    let _ = change(&evidence).exchange(
        input,
        Method::Post,
        &format!("{BASE}/triggers"),
        Some(&format!(
            r#"{{"container_id":"{WORK}","name":"event",{DEST},{fields}}}"#
        )),
        &response,
    );
    for url in [
        queue.replace(PROJECT, NS),
        queue.replace(base, "https://other.example.com"),
        format!("{queue}?next=1"),
    ] {
        let cfg = CreateTriggerRequestSQSConfig::object("fr-par", base, "example", "inert", &url)?;
        let reason = if url.contains('?') {
            ContractError::Value
        } else {
            ContractError::Scope
        };
        change(&evidence).rejects(
            &CreateTrigger::request(WORK, "event", &dest)?.with(CreateTrigger::SQS_CONFIG, &cfg)?,
            reason,
        );
    }
    Ok(())
}

#[test]
fn nats_server_identity_literal_subject_and_non_echo() -> Result<()> {
    let evidence = create(TriggerSource::Nats("work.started", Region::FrPar));
    let dest = CreateTriggerRequestDestinationConfig::object("/events", "post")?;
    let server = "nats://nats.mnq.fr-par.scaleway.com:4222";
    let urls = [server];
    let cfg = CreateTriggerRequestNATSConfig::object(&urls, "work.started", "placeholder")?;
    let input =
        CreateTrigger::request(WORK, "event", &dest)?.with(CreateTrigger::NATS_CONFIG, &cfg)?;
    let fields = format!(
        r#""nats_config":{{"server_urls":["{server}"],"subject":"work.started","credentials_file_content":"placeholder"}}"#
    );
    let out = output(
        "nats",
        &fields.replace(r#","credentials_file_content":"placeholder""#, ""),
    );
    invalid(
        change(&evidence),
        &input,
        &out.replace(server, "nats://other.example.com:4222"),
        ContractError::Scope,
    );
    invalid(
        change(&evidence),
        &input,
        &output("nats", &fields),
        ContractError::Value,
    );
    let _ = change(&evidence).exchange(
        input,
        Method::Post,
        &format!("{BASE}/triggers"),
        Some(&format!(
            r#"{{"container_id":"{WORK}","name":"event",{DEST},{fields}}}"#
        )),
        &out,
    );
    let cfg = CreateTriggerRequestNATSConfig::object(&urls, "work.*", "placeholder")?;
    change(&evidence).rejects(
        &CreateTrigger::request(WORK, "event", &dest)?.with(CreateTrigger::NATS_CONFIG, &cfg)?,
        ContractError::Value,
    );
    Ok(())
}
