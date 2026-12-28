use super::*;
use ContractError::{
    Combination, Duplicate, Intent as Denied, Limit, Missing, Scope, Value as Invalid,
};

#[test]
fn archive_boundaries() -> Result<()> {
    let bucket = S3Address::Path(ok(BucketName::new("function-builds")));
    for n in [0, 104_857_601, u64::MAX] {
        change(&Change::Upload(rid(WORK), n, bucket))
            .rejects(&GetFunctionUploadURL::request(WORK, n)?, Limit);
    }
    let request = GetFunctionUploadURL::request(WORK, 42)?;
    let selection = Change::Upload(rid(WORK), 42, bucket);
    let cx = change(&selection);
    read().rejects(&request, Denied);
    change(&Change::Upload(rid(WORK), 43, bucket)).rejects(&request, Denied);
    change(&Change::Download(rid(WORK), bucket)).rejects(&request, Denied);
    let good = "https://s3.fr-par.scw.cloud/function-builds/code.zip";
    invalid(
        cx,
        &request,
        &format!(
            r#"{{"url":"{good}","headers":{{"content-length":["42"],"Content-Length":["42"]}}}}"#
        ),
        Duplicate,
    );
    for wrong in [
        good.replace("fr-par", "nl-ams"),
        good.replace("function-builds", "other"),
        good.replace("scw.cloud", "example.com"),
    ] {
        invalid(cx, &request, &format!(r#"{{"url":"{wrong}"}}"#), Scope);
    }
    for field in [
        r#""Authorization":["forbidden"]"#,
        r#""Content-Length":["41"]"#,
        r#""Host":["other.example.com"]"#,
        r#""Content-Type":["application/zip\n"]"#,
    ] {
        invalid(
            cx,
            &request,
            &format!(r#"{{"url":"{good}","headers":{{{field}}}}}"#),
            Invalid,
        );
    }
    Ok(())
}

#[test]
fn scope_stale_deployment_and_sensitive_reads() -> Result<()> {
    let request = DeployFunction::request(WORK)?;
    for state in [
        Deployment::Pending,
        Deployment::Locked,
        Deployment::Deleting,
        Deployment::Unknown,
    ] {
        change(&Change::DeployFunction(Workload {
            state,
            ..existing()
        }))
        .rejects(&request, Denied);
    }
    let deploy = Change::DeployFunction(existing());
    let cx = change(&deploy);
    Case {
        intent: cx.intent.accept_contract(),
        ..cx
    }
    .rejects(&request, Denied);
    Case {
        intent: cx.intent.serverless(
            ok(ProjectId::new(PROJECT)),
            Region::NlAms,
            Track::FunctionsBeta1,
            &deploy,
        ),
        ..cx
    }
    .rejects(&request, Scope);
    change(&Change::DeleteFunction(existing())).rejects(&request, Denied);
    Case {
        intent: Intent::default(),
        ..read()
    }
    .rejects(&GetFunction::request(WORK)?, Denied);
    read().rejects(&ListNamespaces::request()?, Missing);
    read().rejects(&ListTokens::request()?, Combination);
    read().rejects(
        &ListFunctions::request(NS)?.with(ListFunctions::PAGE_SIZE, 101)?,
        Limit,
    );
    read().rejects(
        &ListFunctions::request(NS)?.with(ListFunctions::PROJECT_ID, OTHER)?,
        Scope,
    );
    let response = function("ready");
    for bad in [
        response.replace(NS, OTHER),
        response.replace(WORK, OTHER),
        response.replace("fr-par", "nl-ams"),
    ] {
        invalid(cx, &request, &bad, Scope);
    }
    invalid(
        read(),
        &GetNamespace::request(NS)?,
        &namespace().replace(PROJECT, OTHER),
        Scope,
    );
    invalid(
        read(),
        &GetFunction::request(WORK)?,
        &response.replace(r#""status""#, r#""error_message":"failed","status""#),
        Invalid,
    );
    invalid(
        read(),
        &ListFunctions::request(NS)?,
        &format!(r#"{{"functions":[{response},{response}],"total_count":2}}"#),
        Duplicate,
    );
    Ok(())
}

#[test]
fn scaling_redeployment_and_exposure_require_matching_intent() -> Result<()> {
    let policy = Policy {
        privacy: Some("private"),
        ..Policy::default()
    };
    let create = CreateFunction::request("runner", NS, "python312", "private")?;
    change(&Change::CreateFunction(
        rid(NS),
        "runner",
        "python312",
        Policy {
            privacy: Some("public"),
            ..policy
        },
    ))
    .rejects(&create, Denied);
    change(&Change::CreateFunction(
        rid(NS),
        "runner",
        "python312",
        policy,
    ))
    .rejects(&create.with(CreateFunction::HANDLER, "../entry")?, Invalid);
    for (minimum, maximum) in [(0, 0), (2, 1), (1, 101)] {
        let policy = Policy {
            minimum: Some(minimum),
            maximum: Some(maximum),
            ..Policy::default()
        };
        change(&Change::UpdateFunction(
            existing(),
            Redeploy::Automatic,
            policy,
        ))
        .rejects(
            &UpdateFunction::request(WORK)?
                .with(UpdateFunction::MIN_SCALE, minimum)?
                .with(UpdateFunction::MAX_SCALE, maximum)?,
            Invalid,
        );
    }
    for deadline in ["0s", "-1s", "3601s", "60"] {
        let policy = Policy {
            timeout: Some(deadline),
            ..Policy::default()
        };
        change(&Change::UpdateFunction(
            existing(),
            Redeploy::Automatic,
            policy,
        ))
        .rejects(
            &UpdateFunction::request(WORK)?.with(UpdateFunction::TIMEOUT, deadline)?,
            Invalid,
        );
    }
    change(&Change::UpdateFunction(
        existing(),
        Redeploy::StageOnly,
        Policy::default(),
    ))
    .rejects(
        &UpdateFunction::request(WORK)?.with(UpdateFunction::DESCRIPTION, "new")?,
        Denied,
    );
    change(&Change::UpdateNamespace(
        rid(NS),
        Deployment::Pending,
        Environment::default(),
    ))
    .rejects(
        &UpdateNamespace::request(NS)?.with(UpdateNamespace::DESCRIPTION, "new")?,
        Denied,
    );
    Ok(())
}

#[test]
fn invalid_cron_domain_messaging_and_token_scope() -> Result<()> {
    for schedule in [
        "* * * *",
        "* * * * * *",
        "*/0 * * * *",
        "0 24 * * *",
        "0 0 0 * *",
        "0 1 * * 5-2",
        "@hourly",
    ] {
        change(&Change::CreateCron(rid(WORK), schedule))
            .rejects(&CreateCron::request(WORK, schedule)?, Invalid);
    }
    for bad in [
        "127.0.0.1",
        "https://work.example.com",
        "a.example.com\ninvalid",
        "*.example.com",
        "a.local",
    ] {
        change(&Change::CreateDomain(rid(WORK), bad))
            .rejects(&CreateDomain::request(bad, WORK)?, Invalid);
    }
    let cfg = CreateTriggerRequestMnqSqsClientConfig::object("work", OTHER, "fr-par")?;
    change(&Change::CreateTrigger(
        rid(WORK),
        Events::Queue("work", Region::FrPar),
    ))
    .rejects(
        &CreateTrigger::request("events", WORK)?.with(CreateTrigger::SCW_SQS_CONFIG, &cfg)?,
        Scope,
    );
    let nats = CreateTriggerRequestMnqNatsClientConfig::object("events.>", LINK, "fr-par")?;
    change(&Change::CreateTrigger(
        rid(WORK),
        Events::Subject("events.>", rid(LINK), Region::FrPar),
    ))
    .rejects(
        &CreateTrigger::request("events", WORK)?.with(CreateTrigger::SCW_NATS_CONFIG, &nats)?,
        Invalid,
    );
    let then = Timestamp::parse(END)?;
    change(&Change::CreateToken(
        Recipient::Workload(rid(WORK)),
        then,
        then,
    ))
    .rejects(
        &CreateToken::request(END)?.with(CreateToken::FUNCTION_ID, WORK)?,
        Denied,
    );
    Ok(())
}

#[test]
fn secret_edit_is_not_inferred_from_omission_or_duplicate_keys() -> Result<()> {
    let edit = Secret::object()?.with(Secret::KEY, "SAMPLE")?;
    let entries = [&edit];
    let request = UpdateNamespace::request(NS)?
        .with(UpdateNamespace::SECRET_ENVIRONMENT_VARIABLES, &entries)?;
    let selection = Change::UpdateNamespace(
        rid(NS),
        Deployment::Ready,
        Environment {
            plain: None,
            secrets: &[SecretEdit::Set("SAMPLE")],
        },
    );
    change(&selection).rejects(&request, Missing);
    let collision = Change::UpdateNamespace(
        rid(NS),
        Deployment::Ready,
        Environment {
            plain: Some(&["SAMPLE"]),
            secrets: &[SecretEdit::Remove("SAMPLE")],
        },
    );
    change(&collision).rejects(
        &UpdateNamespace::request(NS)?
            .with(UpdateNamespace::SECRET_ENVIRONMENT_VARIABLES, &entries)?
            .with(
                UpdateNamespace::ENVIRONMENT_VARIABLES,
                &[("SAMPLE", "plain")],
            )?,
        Duplicate,
    );
    let malformed=namespace().replace(r#""status""#,r#""secret_environment_variables":[{"key":"SAMPLE","value":"forbidden","hashed_value":"redacted"}],"status""#);
    invalid(read(), &GetNamespace::request(NS)?, &malformed, Invalid);
    let removal = Change::UpdateNamespace(
        rid(NS),
        Deployment::Ready,
        Environment {
            plain: None,
            secrets: &[SecretEdit::Remove("SAMPLE")],
        },
    );
    invalid(
        change(&removal),
        &request,
        &malformed.replace(r#""value":"forbidden","#, ""),
        Scope,
    );
    Ok(())
}
