use super::*;
use GithubRunnerConfigurationInput as Github;
use GitlabRunnerConfigurationInput as Gitlab;
use RunnerConfigurationV2Input as Config;

const GH: &str = "https://github.example.test/org/project";
const GL: &str = "https://gitlab.example.test/example";

fn runner() -> String {
    format!(
        concat!(
            r#"{{"id":"{}","zone":"fr-par-3","status":"enabled","configuration":{{"name":"worker","#,
            r#""provider":"github","github_configuration":{{"url":"{}","labels":["mac"]}}}}}}"#
        ),
        RUNNER, GH
    )
}

fn current() -> Result<ControlResponse<GetRunner>> {
    Ok(case().exchange(
        GetRunner::request(RUNNER)?,
        Method::Get,
        &format!("{BASE}/runners/{RUNNER}"),
        None,
        &runner(),
    ))
}

#[test]
fn providers_are_selected_separately_and_tokens_need_not_be_echoed() -> Result<()> {
    let source = Github::object()?
        .with(Github::URL, GH)?
        .with(Github::TOKEN, "example")?
        .with(Github::LABELS, &["mac"])?;
    let config = Config::object()?
        .with(Config::NAME, "worker")?
        .with(Config::PROVIDER, "github")?
        .with(Config::GITHUB_CONFIGURATION, &source)?;
    let evidence = review::<CreateRunner>(&[]).runner_destination("github", GH);
    let request = CreateRunner::request(PROJECT, &config)?;
    let body = format!(
        concat!(
            r#"{{"project_id":"{}","runner_configuration":{{"name":"worker","provider":"github","#,
            r#""github_configuration":{{"url":"{}","token":"example","labels":["mac"]}}}}}}"#
        ),
        PROJECT, GH
    );
    let _ = approved(&evidence).exchange(
        request,
        Method::Post,
        &format!("{BASE}/runners"),
        Some(&body),
        &runner(),
    );

    let list = ListRunners::request()?
        .with(ListRunners::PROJECT_ID, PROJECT)?
        .with(ListRunners::SERVER_ID, ID)?
        .with(ListRunners::PAGE, 1)?
        .with(ListRunners::PAGE_SIZE, 2)?;
    let response = case().exchange(
        list,
        Method::Get,
        &format!("{BASE}/runners?server_id={ID}&project_id={PROJECT}&page=1&page_size=2"),
        None,
        &format!(r#"{{"runners":[{}],"total_count":1}}"#, runner()),
    );
    assert_eq!(response.page().map(Page::count), Some(1));

    let old = current()?;
    let new = Gitlab::object()?
        .with(Gitlab::URL, GL)?
        .with(Gitlab::TOKEN, "example")?;
    let config = Config::object()?
        .with(Config::NAME, "new")?
        .with(Config::PROVIDER, "gitlab")?
        .with(Config::GITLAB_CONFIGURATION, &new)?;
    let evidence = review::<UpdateRunner>(&[RUNNER])
        .runner(&old)
        .effects(&[ReplaceRunners])
        .runner_destination("gitlab", GL);
    let request = UpdateRunner::request(RUNNER, &config)?;
    let body = format!(
        concat!(
            r#"{{"runner_configuration":{{"name":"new","provider":"gitlab","#,
            r#""gitlab_configuration":{{"url":"{}","token":"example"}}}}}}"#
        ),
        GL
    );
    let result = format!(
        concat!(
            r#"{{"id":"{}","zone":"fr-par-3","status":"waiting","configuration":{{"name":"new","#,
            r#""provider":"gitlab","gitlab_configuration":{{"url":"{}"}}}}}}"#
        ),
        RUNNER, GL
    );
    let _ = approved(&evidence).exchange(
        request,
        Method::Patch,
        &format!("{BASE}/runners/{RUNNER}"),
        Some(&body),
        &result,
    );
    let delete = review::<DeleteRunner>(&[RUNNER])
        .runner(&old)
        .effects(&[ReplaceRunners]);
    let _ = approved(&delete).exchange(
        DeleteRunner::request(RUNNER)?,
        Method::Delete,
        &format!("{BASE}/runners/{RUNNER}"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn local_access_requires_explicit_review_even_for_reads() -> Result<()> {
    let read = GetUserConfiguration::request()?;
    case().rejects(&read, ContractError::Intent);
    let evidence = review::<GetUserConfiguration>(&[]).effects(&[LocalConfiguration]);
    let current = approved(&evidence).exchange(
        read,
        Method::Get,
        &format!("{BASE}/user-configuration"),
        None,
        r#"{"vnc_password":"example","ssh_keys":["example"],"runner_configurations":[]}"#,
    );
    let password = current
        .data()?
        .get(UserConfiguration::VNC_PASSWORD)?
        .required()?;
    assert_eq!(format!("{password:?}"), "Observed([redacted])");
    let status = UpdateRunnerConfigurationStatus::request(&[(RUNNER, "not ready")])?;
    let evidence = review::<UpdateRunnerConfigurationStatus>(&[])
        .effects(&[LocalConfiguration])
        .runners(&[RUNNER]);
    let bare = Case {
        intent: Intent::default().apple(&evidence),
        ..case()
    };
    bare.rejects(&status, ContractError::Intent);
    let _ = approved(&evidence).exchange(
        status,
        Method::Patch,
        &format!("{BASE}/runner-configuration-status"),
        Some(&format!(
            r#"{{"runner_errors":{{"{RUNNER}":"not ready"}}}}"#
        )),
        "{}",
    );
    Ok(())
}

#[test]
fn replacement_must_match_the_reviewed_runner_set() -> Result<()> {
    use AppliedRunnerConfigurations as Applied;
    let typ = offer()?;
    let old = read_server(&server())?;
    let evidence = review::<UpdateServer>(&[ID])
        .observed_at(Timestamp::parse(NOW)?)
        .server(&old)
        .lease(lease(&typ)?)
        .runners(&[RUNNER]);
    let config = Applied::object()?.with(Applied::RUNNER_CONFIGURATION_IDS, &[RUNNER])?;
    let patch =
        UpdateServer::request(ID)?.with(UpdateServer::APPLIED_RUNNER_CONFIGURATIONS, &config)?;
    approved(&evidence).rejects(&patch, ContractError::Intent);
    let change = evidence.effects(&[ReplaceRunners]);
    approved(&change.runners(&[OTHER])).rejects(&patch, ContractError::Intent);
    let path = format!("{BASE}/servers/{ID}");
    let body = format!(
        r#"{{"applied_runner_configurations":{{"runner_configuration_ids":["{RUNNER}"]}}}}"#
    );
    let reply = server().replace(
        r#""kext_enabled":false"#,
        &format!(r#""applied_runner_configuration_ids":["{RUNNER}"]"#),
    );
    invalid::bad_change(
        approved(&change),
        &patch,
        Method::Patch,
        &path,
        &body,
        &reply.replace(RUNNER, OTHER),
    )?;
    let _ = approved(&change).exchange(patch, Method::Patch, &path, Some(&body), &reply);
    Ok(())
}

#[test]
fn legacy_inline_configuration_requires_a_reviewed_download_and_no_applied_ids() -> Result<()> {
    use RunnerConfigurationInput as Legacy;
    let typ = offer()?;
    let base = review::<CreateServer>(&[])
        .names(&["studio"])
        .lease(lease(&typ)?)
        .runner_destination("github", GH);
    let config = Legacy::object()?
        .with(Legacy::NAME, "worker")?
        .with(Legacy::TOKEN, "example")?
        .with(Legacy::URL, GH)?
        .with(Legacy::PROVIDER, "github")?
        .with(Legacy::DOWNLOAD_RUNNER, true)?
        .with(Legacy::ACTION, "add")?;
    let request = || {
        CreateServer::request("studio", PROJECT, "M2-M")?
            .with(CreateServer::RUNNER_CONFIGURATION, &config)
    };
    approved(&base).rejects(&request()?, ContractError::Intent);
    let confirmed = base.effects(&[DownloadRunner]);
    let applied = AppliedRunnerConfigurations::object()?.with(
        AppliedRunnerConfigurations::RUNNER_CONFIGURATION_IDS,
        &[RUNNER],
    )?;
    approved(&confirmed).rejects(
        &request()?.with(CreateServer::APPLIED_RUNNER_CONFIGURATIONS, &applied)?,
        ContractError::Combination,
    );
    let body = format!(
        concat!(
            r#"{{"name":"studio","project_id":"{}","type":"M2-M","runner_configuration":{{"#,
            r#""name":"worker","url":"{}","token":"example","provider":"github","download_runner":true,"action":"add"}}}}"#
        ),
        PROJECT, GH
    );
    let reply = server().replace(
        r#""kext_enabled":false"#,
        &format!(r#""runner_configuration":{{"provider":"github","url":"{GH}","name":"worker"}}"#),
    );
    let _ = approved(&confirmed).exchange(
        request()?,
        Method::Post,
        &format!("{BASE}/servers"),
        Some(&body),
        &reply,
    );
    Ok(())
}

#[test]
fn runner_destination_and_branch_are_independently_reviewed() -> Result<()> {
    let source = Github::object()?
        .with(Github::URL, GH)?
        .with(Github::TOKEN, "example")?;
    let base = || Config::object()?.with(Config::NAME, "worker");
    let config = base()?
        .with(Config::PROVIDER, "github")?
        .with(Config::GITHUB_CONFIGURATION, &source)?;
    let request = CreateRunner::request(PROJECT, &config)?;
    for (provider, url) in [("github", GL), ("gitlab", GH)] {
        let change = review::<CreateRunner>(&[]).runner_destination(provider, url);
        approved(&change).rejects(&request, ContractError::Intent);
    }
    let evidence = review::<CreateRunner>(&[]).runner_destination("github", GH);
    let mismatch = base()?
        .with(Config::PROVIDER, "gitlab")?
        .with(Config::GITHUB_CONFIGURATION, &source)?;
    approved(&evidence).rejects(
        &CreateRunner::request(PROJECT, &mismatch)?,
        ContractError::Combination,
    );
    let missing = Github::object()?.with(Github::URL, GH)?;
    let config = base()?
        .with(Config::PROVIDER, "github")?
        .with(Config::GITHUB_CONFIGURATION, &missing)?;
    approved(&evidence).rejects(
        &CreateRunner::request(PROJECT, &config)?,
        ContractError::Missing,
    );
    for url in [
        "http://runner.example.test",
        "https://runner.example.test/a?b",
        "https://runner.example.test/a/../b",
    ] {
        let source = Github::object()?
            .with(Github::URL, url)?
            .with(Github::TOKEN, "example")?;
        let config = base()?
            .with(Config::PROVIDER, "github")?
            .with(Config::GITHUB_CONFIGURATION, &source)?;
        let confirmed = evidence.runner_destination("github", url);
        approved(&confirmed).rejects(
            &CreateRunner::request(PROJECT, &config)?,
            ContractError::Value,
        );
    }
    let old = current()?;
    approved(
        &review::<DeleteRunner>(&[OTHER])
            .runner(&old)
            .effects(&[ReplaceRunners]),
    )
    .rejects(&DeleteRunner::request(OTHER)?, ContractError::Scope);
    approved(&review::<DeleteRunner>(&[RUNNER]).runner(&old))
        .rejects(&DeleteRunner::request(RUNNER)?, ContractError::Intent);
    Ok(())
}

#[test]
fn inconsistent_runner_responses_and_local_status_channels_fail_closed() -> Result<()> {
    let get = GetRunner::request(RUNNER)?;
    let path = format!("{BASE}/runners/{RUNNER}");
    for data in [
        runner().replace(RUNNER, OTHER),
        runner().replace("fr-par-3", "fr-par-1"),
        runner().replace(r#""provider":"github""#, r#""provider":"gitlab""#),
        runner().replace(r#""mac""#, r#""mac","mac""#),
        runner().replace(GH, "http://runner.example.test"),
    ] {
        case().rejects_body(&get, &path, &data);
    }
    let read = review::<GetUserConfiguration>(&[]).effects(&[LocalConfiguration]);
    for data in ["{}", r#"{"vnc_password":""}"#, r#"{"ssh_keys":["a","a"]}"#] {
        approved(&read).rejects_body(
            &GetUserConfiguration::request()?,
            &format!("{BASE}/user-configuration"),
            data,
        );
    }
    let status = UpdateRunnerConfigurationStatus::request(&[(RUNNER, "not ready")])?;
    let evidence = review::<UpdateRunnerConfigurationStatus>(&[])
        .effects(&[LocalConfiguration])
        .runners(&[RUNNER]);
    approved(&evidence.runners(&[OTHER])).rejects(&status, ContractError::Intent);
    invalid::bad_change(
        approved(&evidence),
        &status,
        Method::Patch,
        &format!("{BASE}/runner-configuration-status"),
        &format!(r#"{{"runner_errors":{{"{RUNNER}":"not ready"}}}}"#),
        r#"{"error":"unavailable"}"#,
    )?;
    Ok(())
}
