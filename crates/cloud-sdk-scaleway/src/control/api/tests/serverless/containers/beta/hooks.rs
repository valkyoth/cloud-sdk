use super::*;

#[test]
fn cron_invocation_is_reviewed_as_recurring_work() -> Result<()> {
    let path = format!("{BASE}/crons/{OTHER}");
    let expression = "30 6 * * 1-5";
    let item = format!(
        r#"{{"id":"{OTHER}","container_id":"{WORK}","schedule":"{expression}","status":"ready","region":"fr-par"}}"#
    );
    let value = crate::wire::json::decode(br#"{"kind":"weekday"}"#, 128)?;
    let _=change(&Change::CreateCron(rid(WORK),expression)).exchange(
        CreateCron::request(WORK,expression)?.with(CreateCron::ARGS,&[("work",&value)])?,
        Method::Post,&format!("{BASE}/crons"),
        Some(&format!(r#"{{"container_id":"{WORK}","schedule":"{expression}","args":{{"work":{{"kind":"weekday"}}}}}}"#)),&item);
    let _ = read().exchange(GetCron::request(OTHER)?, Method::Get, &path, None, &item);
    let _ = read().exchange(
        ListCrons::request(WORK)?,
        Method::Get,
        &format!("{BASE}/crons?container_id={WORK}"),
        None,
        &page("crons", &item),
    );
    let _ = change(&Change::UpdateCron(
        rid(OTHER),
        rid(WORK),
        Some("0 10 * * *"),
    ))
    .exchange(
        UpdateCron::request(OTHER)?.with(UpdateCron::SCHEDULE, "0 10 * * *")?,
        Method::Patch,
        &path,
        Some(r#"{"schedule":"0 10 * * *"}"#),
        &item.replace(expression, "0 10 * * *"),
    );
    let _ = change(&Change::DeleteCron(rid(OTHER))).exchange(
        DeleteCron::request(OTHER)?,
        Method::Delete,
        &path,
        None,
        &item.replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn domain_is_data_not_an_invocation() -> Result<()> {
    let path = format!("{BASE}/domains/{OTHER}");
    let item = format!(
        r#"{{"id":"{OTHER}","container_id":"{WORK}","hostname":"{HOST}","url":"https://{HOST}/","status":"ready"}}"#
    );
    let _ = change(&Change::CreateDomain(rid(WORK), HOST)).exchange(
        CreateDomain::request(HOST, WORK)?,
        Method::Post,
        &format!("{BASE}/domains"),
        Some(&format!(
            r#"{{"hostname":"{HOST}","container_id":"{WORK}"}}"#
        )),
        &item,
    );
    let _ = read().exchange(GetDomain::request(OTHER)?, Method::Get, &path, None, &item);
    let _ = read().exchange(
        ListDomains::request(WORK)?,
        Method::Get,
        &format!("{BASE}/domains?container_id={WORK}"),
        None,
        &page("domains", &item),
    );
    let _ = change(&Change::DeleteDomain(rid(OTHER))).exchange(
        DeleteDomain::request(OTHER)?,
        Method::Delete,
        &path,
        None,
        &item.replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn expiring_token_and_revocation_are_distinct() -> Result<()> {
    let path = format!("{BASE}/tokens/{OTHER}");
    let item = format!(
        r#"{{"id":"{OTHER}","container_id":"{WORK}","expires_at":"{END}","status":"ready"}}"#
    );
    let now = Timestamp::parse("2026-02-28T00:00:00Z")?;
    let issue = Change::CreateToken(Recipient::Workload(rid(WORK)), now, Timestamp::parse(END)?);
    let response = change(&issue).exchange(
        CreateToken::request(END)?.with(CreateToken::CONTAINER_ID, WORK)?,
        Method::Post,
        &format!("{BASE}/tokens"),
        Some(&format!(
            r#"{{"container_id":"{WORK}","expires_at":"{END}"}}"#
        )),
        &item.replace(r#""status""#, r#""token":"inert-example","status""#),
    );
    let value = response.data()?.get(Token::TOKEN)?.required()?;
    assert!(!format!("{value:?}").contains("inert-example"));
    let _ = read().exchange(GetToken::request(OTHER)?, Method::Get, &path, None, &item);
    let _ = read().exchange(
        ListTokens::request()?.with(ListTokens::CONTAINER_ID, WORK)?,
        Method::Get,
        &format!("{BASE}/tokens?container_id={WORK}"),
        None,
        &page("tokens", &item),
    );
    let _ = change(&Change::DeleteToken(rid(OTHER))).exchange(
        DeleteToken::request(OTHER)?,
        Method::Delete,
        &path,
        None,
        &item.replace("ready", "deleting"),
    );
    Ok(())
}

#[test]
fn trigger_binds_messaging_source_to_selected_project() -> Result<()> {
    let path = format!("{BASE}/triggers/{OTHER}");
    let cfg = CreateTriggerRequestMnqSqsClientConfig::object("work", PROJECT, "fr-par")?;
    let fields = format!(
        r#""name":"events","container_id":"{WORK}","scw_sqs_config":{{"queue":"work","mnq_project_id":"{PROJECT}","mnq_region":"fr-par"}}"#
    );
    let item = format!(r#"{{"id":"{OTHER}","input_type":"scw_sqs","status":"ready",{fields}}}"#);
    let _ = change(&Change::CreateTrigger(
        rid(WORK),
        Events::Queue("work", Region::FrPar),
    ))
    .exchange(
        CreateTrigger::request("events", WORK)?.with(CreateTrigger::SCW_SQS_CONFIG, &cfg)?,
        Method::Post,
        &format!("{BASE}/triggers"),
        Some(&format!("{{{fields}}}")),
        &item,
    );
    let _ = read().exchange(GetTrigger::request(OTHER)?, Method::Get, &path, None, &item);
    let _ = read().exchange(
        ListTriggers::request()?.with(ListTriggers::CONTAINER_ID, WORK)?,
        Method::Get,
        &format!("{BASE}/triggers?container_id={WORK}"),
        None,
        &page("triggers", &item),
    );
    let _ = change(&Change::UpdateTrigger(rid(OTHER))).exchange(
        UpdateTrigger::request(OTHER)?.with(UpdateTrigger::NAME, "new-events")?,
        Method::Patch,
        &path,
        Some(r#"{"name":"new-events"}"#),
        &item.replace("events", "new-events"),
    );
    let _ = change(&Change::DeleteTrigger(rid(OTHER))).exchange(
        DeleteTrigger::request(OTHER)?,
        Method::Delete,
        &path,
        None,
        &item.replace("ready", "deleting"),
    );
    Ok(())
}
