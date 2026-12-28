use super::*;

#[test]
fn start_requires_fresh_approval_and_exact_verbose_choice() -> Result<()> {
    let request = StartWorkflowDefinition::request(ITEM)?;
    let choice = Change::Workflow(Action::Start {
        source: source(),
        verbose: None,
        variables: None,
    });
    let prior = review(&choice);
    read().rejects(&request, ContractError::Intent);
    Case {
        intent: prior.intent.accept_contract(),
        ..prior
    }
    .rejects(&request, ContractError::Intent);
    Case {
        intent: Intent::default(),
        ..read()
    }
    .rejects(&GetWorkflowRun::request(LINK)?, ContractError::Intent);
    for (project, region) in [(PROJECT, Region::ItMil), (NETWORK, Region::FrPar)] {
        let crossed = Case {
            intent: read()
                .intent
                .analytics(ok(ProjectId::new(project)), region, &choice),
            ..read()
        };
        crossed.rejects(&request, ContractError::Scope);
    }
    prior.rejects(
        &StartWorkflowDefinition::request(OTHER)?,
        ContractError::Intent,
    );
    prior.rejects(
        &StartWorkflowDefinition::request(ITEM)?.with(StartWorkflowDefinition::VERBOSE, true)?,
        ContractError::Intent,
    );
    prior.rejects(
        &StartWorkflowDefinition::request(ITEM)?.with(
            StartWorkflowDefinition::ENVIRONMENT_VARIABLES,
            &[("MODE", "fixture")],
        )?,
        ContractError::Intent,
    );
    let response = run("running");
    for wrong in [
        response.replace(OTHER, LINK),
        response.replace(ITEM, NETWORK),
        response.replace("false", "true"),
        response.replace(PROJECT, ORG),
        response.replace("manual", "scheduled"),
    ] {
        invalid(prior, &request, &wrong, ContractError::Scope);
    }
    Ok(())
}

#[test]
fn no_replay_or_deletion_of_running_work() -> Result<()> {
    let active = prior(State::Running);
    for state in [
        State::Paused,
        State::Pausing,
        State::Unconfirmed,
        State::Succeeded,
        State::Interrupting,
    ] {
        review(&Change::Workflow(Action::Pause(prior(state))))
            .rejects(&PauseWorkflowRun::request(LINK)?, ContractError::Intent);
    }
    for state in [
        State::Queued,
        State::Running,
        State::Paused,
        State::Pausing,
        State::Interrupting,
        State::Unconfirmed,
    ] {
        review(&Change::Workflow(Action::DeleteRun(prior(state))))
            .rejects(&DeleteWorkflowRun::request(LINK)?, ContractError::Intent);
    }
    let pause = Change::Workflow(Action::Pause(active));
    let stop = Change::Workflow(Action::Terminate(active));
    review(&pause).rejects(&ResumeWorkflowRun::request(LINK)?, ContractError::Intent);
    review(&pause).rejects(&PauseWorkflowRun::request(OTHER)?, ContractError::Intent);
    review(&Change::Workflow(Action::Resume(active)))
        .rejects(&ResumeWorkflowRun::request(LINK)?, ContractError::Intent);
    review(&Change::Workflow(Action::Terminate(prior(State::Failed))))
        .rejects(&TerminateWorkflowRun::request(LINK)?, ContractError::Intent);
    invalid(
        review(&stop),
        &TerminateWorkflowRun::request(LINK)?,
        &run("interrupting").replace(ITEM, NETWORK),
        ContractError::Scope,
    );
    Ok(())
}

#[test]
fn invalid_calendar_limits_and_overrides() -> Result<()> {
    for (expression, zone) in [
        ("*/0 * * * *", "UTC"),
        ("0 11 * *", "UTC"),
        ("60 11 * * *", "UTC"),
        ("0 23 * * 7-1", "UTC"),
        ("0 6 * * *", "Europe/../Paris"),
    ] {
        let schedule = Schedule {
            expression,
            timezone: zone,
            ..SCHEDULE
        };
        let decision = Change::Workflow(Action::Update(
            source(),
            Settings {
                schedule: Some(schedule),
                ..Default::default()
            },
        ));
        let cfg = UpdateWorkflowDefinitionRequestCronScheduleConfig::object()?
            .with(
                UpdateWorkflowDefinitionRequestCronScheduleConfig::SCHEDULE,
                expression,
            )?
            .with(
                UpdateWorkflowDefinitionRequestCronScheduleConfig::TIMEZONE_IDENTIFIER,
                zone,
            )?
            .with(
                UpdateWorkflowDefinitionRequestCronScheduleConfig::OVERLAP,
                "forbid",
            )?;
        review(&decision).rejects(
            &UpdateWorkflowDefinition::request(ITEM)?
                .with(UpdateWorkflowDefinition::CRON_SCHEDULE, &cfg)?,
            ContractError::Value,
        );
    }
    for limit in ["0s", "-1s", "86401s", "invalid"] {
        let choice = Change::Workflow(Action::Update(
            source(),
            Settings {
                timeout: Some(limit),
                ..Default::default()
            },
        ));
        review(&choice).rejects(
            &UpdateWorkflowDefinition::request(ITEM)?
                .with(UpdateWorkflowDefinition::WORKFLOW_TIMEOUT, limit)?,
            ContractError::Value,
        );
    }
    let big = "x".repeat(32_769);
    let variables = [("MODE", big.as_str())];
    let choice = Change::Workflow(Action::Update(
        source(),
        Settings {
            variables: Some(&["MODE"]),
            ..Default::default()
        },
    ));
    review(&choice).rejects(
        &UpdateWorkflowDefinition::request(ITEM)?
            .with(UpdateWorkflowDefinition::ENVIRONMENT_VARIABLES, &variables)?,
        ContractError::Limit,
    );
    assert_eq!(
        UpdateWorkflowDefinition::request(ITEM)?
            .with_null(UpdateWorkflowDefinition::CRON_SCHEDULE)
            .err(),
        Some(ContractError::Value)
    );
    Ok(())
}

#[test]
fn version_identity_and_history_are_not_inferred() -> Result<()> {
    let item = GetWorkflowDefinition::request(ITEM)?;
    let out = definition();
    invalid(
        read(),
        &item,
        &out.replace("true", "false"),
        ContractError::Missing,
    );
    let two = out.replace(
        &version(),
        &format!("{},{}", version(), version().replace(OTHER, LINK)),
    );
    invalid(read(), &item, &two, ContractError::Duplicate);
    let choice = Change::Workflow(Action::EditVersion {
        source: source(),
        current: true,
        dsl: Some(DSL),
    });
    let req =
        UpdateWorkflowVersion::request(OTHER)?.with(UpdateWorkflowVersion::WORKFLOW_DSL, DSL)?;
    invalid(
        review(&choice),
        &req,
        &version().replace("true", "false"),
        ContractError::Scope,
    );
    invalid(
        review(&choice),
        &req,
        &version().replace(OTHER, ITEM),
        ContractError::Scope,
    );
    invalid(
        review(&choice),
        &req,
        &version().replace("batch", "another"),
        ContractError::Scope,
    );
    review(&choice).rejects(
        &UpdateWorkflowVersion::request(OTHER)?.with_null(UpdateWorkflowVersion::WORKFLOW_DSL)?,
        ContractError::Value,
    );
    let large = "x".repeat(131_073);
    let change = Change::Workflow(Action::EditVersion {
        source: source(),
        current: true,
        dsl: Some(&large),
    });
    review(&change).rejects(
        &UpdateWorkflowVersion::request(OTHER)?
            .with(UpdateWorkflowVersion::WORKFLOW_DSL, &large)?,
        ContractError::Limit,
    );
    Ok(())
}

#[test]
fn inventory_must_match_the_selected_time_window_and_filters() -> Result<()> {
    let list = || ListWorkflowRuns::request()?.with(ListWorkflowRuns::PROJECT_ID, PROJECT);
    let start = "2026-03-01T00:00:00Z";
    read().rejects(
        &list()?
            .with(ListWorkflowRuns::CREATED_AFTER, END)?
            .with(ListWorkflowRuns::CREATED_BEFORE, start)?,
        ContractError::Value,
    );
    let request = list()?
        .with(ListWorkflowRuns::CREATED_AFTER, start)?
        .with(ListWorkflowRuns::CREATED_BEFORE, END)?
        .with(ListWorkflowRuns::STATUSES, &["running"])?
        .with(ListWorkflowRuns::TRIGGER_TYPES, &["manual"])?
        .with(ListWorkflowRuns::WORKFLOW_DEFINITION_ID, ITEM)?;
    let running = run("running");
    for other in [
        running.replace("running", "queued"),
        running.replace("manual", "scheduled"),
        running.replace("2026-03-02T01:00:00Z", start),
        running.replace("2026-03-02T01:00:00Z", END),
        running.replace(ITEM, ORG),
        running.replace(PROJECT, NETWORK),
    ] {
        invalid(
            read(),
            &request,
            &page("workflow_runs", &other),
            ContractError::Scope,
        );
    }
    let org_only = Case {
        account: org(),
        ..read()
    };
    let org_request = || ListWorkflowRuns::request()?.with(ListWorkflowRuns::ORGANIZATION_ID, ORG);
    let _ = org_only.exchange(
        org_request()?,
        Method::Get,
        &format!("{BASE}/workflow-runs?organization_id={ORG}"),
        None,
        &page("workflow_runs", &running),
    );
    org_only.rejects(&GetWorkflowRun::request(LINK)?, ContractError::Scope);
    invalid(
        org_only,
        &org_request()?,
        &page(
            "workflow_runs",
            &running.replace(
                r#""project_id""#,
                &format!(r#""organization_id":"{NETWORK}","project_id""#),
            ),
        ),
        ContractError::Scope,
    );
    Ok(())
}
