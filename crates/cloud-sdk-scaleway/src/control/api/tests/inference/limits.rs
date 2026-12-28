use super::*;
use crate::control::generative_apis::v1::api::{
    ConsumptionLimitsResponse, LimitInput, ListConsumptionLimits, SetConsumptionLimits,
    SetConsumptionLimitsRequestSetConsumptionLimits as Change,
};

const PATH: &str = "/generative-apis/v1/consumption-limits";
const NAME: &str = "qwen3.8-audio";
const TOKENS: &str = r#"{"processing_unit":"token","organization_rate_limit":5000000,"project_rate_limit":{"enabled":true,"value":1000000},"user_daily_budget":{"enabled":true,"value":50000000},"user_monthly_budget":{"enabled":true,"value":1000000000}}"#;
const AUDIO: &str = r#"{"processing_unit":"audio_second","organization_rate_limit":5000000,"project_rate_limit":{"enabled":false,"value":0},"user_daily_budget":{"enabled":false,"value":0},"user_monthly_budget":{"enabled":false,"value":0}}"#;
const CHANGED: &str = r#"{"processing_unit":"audio_second","organization_rate_limit":5000000,"project_rate_limit":{"enabled":true,"value":1800},"user_daily_budget":{"enabled":true,"value":2000000},"user_monthly_budget":{"enabled":true,"value":40000000}}"#;

fn global() -> Case<'static> {
    Case {
        locality: Locality::Global,
        ..read()
    }
}

fn row(units: &str) -> String {
    format!(
        r#"{{"model_id":"{NAME}","organization_id":"{ORG}","project_id":"{PROJECT}","srn":"srn://generative-apis.scw.eu/projects/{PROJECT}/models/{NAME}/consumption-limit","limits":[{units}]}}"#
    )
}

fn list() -> Result<ControlResponse<ListConsumptionLimits>> {
    let request = ListConsumptionLimits::request()?
        .with(ListConsumptionLimits::PROJECT_ID, PROJECT)?
        .with(ListConsumptionLimits::MODEL_ID, NAME)?
        .with(ListConsumptionLimits::PAGE_SIZE, 10)?
        .with(ListConsumptionLimits::PAGE, 1)?
        .with(ListConsumptionLimits::ORDER_BY, "model_id_asc")?;
    let result = global().exchange(
        request,
        Method::Get,
        &format!(
            "{PATH}?model_id={NAME}&order_by=model_id_asc&page=1&page_size=10&project_id={PROJECT}"
        ),
        None,
        &page("consumption_limits", &row(&format!("{TOKENS},{AUDIO}"))),
    );
    assert_eq!(result.page().and_then(Page::total), Some(1));
    Ok(result)
}

fn enabled(amount: i64) -> Result<Record<'static, LimitInput>> {
    LimitInput::object()?
        .with(LimitInput::VALUE, amount)?
        .with(LimitInput::ENABLED, true)
}

fn unit(key: &str) -> Result<Record<'_, Change>> {
    Change::object()?.with(Change::PROCESSING_UNIT, key)
}

#[test]
fn edit_independent_rates_and_budgets_from_the_schema_example() -> Result<()> {
    let current = list()?;
    let tokens = enabled(2_000_000)?;
    let seconds = enabled(1800)?;
    let monthly = enabled(40_000_000)?;
    let token = unit("token")?.with(Change::PROJECT_RATE_LIMIT, &tokens)?;
    let audio = unit("audio_second")?
        .with(Change::PROJECT_RATE_LIMIT, &seconds)?
        .with(Change::USER_DAILY_BUDGET, &tokens)?
        .with(Change::USER_MONTHLY_BUDGET, &monthly)?;
    let changes = [&token, &audio];
    let choice = Review::Limits {
        current: &current,
        project: ok(ProjectId::new(PROJECT)),
        model: NAME,
        changes: &changes,
    };
    let request = SetConsumptionLimits::request(NAME, PROJECT, &changes)?;
    let body = format!(
        r#"{{"model_id":"{NAME}","project_id":"{PROJECT}","limits":[{{"processing_unit":"token","project_rate_limit":{{"enabled":true,"value":2000000}}}},{{"processing_unit":"audio_second","project_rate_limit":{{"enabled":true,"value":1800}},"user_daily_budget":{{"enabled":true,"value":2000000}},"user_monthly_budget":{{"enabled":true,"value":40000000}}}}]}}"#
    );
    let response = row(&format!(
        "{CHANGED},{}",
        TOKENS.replacen("1000000", "2000000", 1)
    ));
    let result = Case {
        intent: global().intent.inference(&choice),
        ..global()
    }
    .exchange(request, Method::Patch, PATH, Some(&body), &response);
    assert_eq!(
        result
            .data()?
            .get(ConsumptionLimitsResponse::LIMITS)?
            .required()?
            .len(),
        2
    );
    Ok(())
}

#[test]
fn disabling_only_one_budget_preserves_the_rest() -> Result<()> {
    let current = list()?;
    let off = LimitInput::object()?.with(LimitInput::ENABLED, false)?;
    let token = unit("token")?.with(Change::USER_DAILY_BUDGET, &off)?;
    let changes = [&token];
    let choice = Review::Limits {
        current: &current,
        project: ok(ProjectId::new(PROJECT)),
        model: NAME,
        changes: &changes,
    };
    let cx = Case {
        intent: global().intent.inference(&choice),
        ..global()
    };
    let request = SetConsumptionLimits::request(NAME, PROJECT, &changes)?;
    let updated = TOKENS.replace(
        r#""enabled":true,"value":50000000"#,
        r#""enabled":false,"value":0"#,
    );
    let response = row(&format!("{updated},{AUDIO}"));
    for wrong in [
        row(&updated),
        row(&format!("{TOKENS},{AUDIO}")),
        response.replace("1000000000", "8000000000"),
        response.replace("5000000", "4500000"),
        response.replace(AUDIO, CHANGED),
        response.replace(ORG, OTHER),
        response.replace(PROJECT, OTHER),
        response.replace(NAME, "other-model"),
    ] {
        malformed(cx, &request, &wrong);
    }
    let body = format!(
        r#"{{"model_id":"{NAME}","project_id":"{PROJECT}","limits":[{{"processing_unit":"token","user_daily_budget":{{"enabled":false}}}}]}}"#
    );
    let reply = cx.exchange(request, Method::Patch, PATH, Some(&body), &response);
    assert_eq!(
        reply
            .data()?
            .get(ConsumptionLimitsResponse::LIMITS)?
            .required()?
            .len(),
        2
    );
    Ok(())
}

#[test]
fn quota_changes_require_complete_evidence_and_bound_inputs() -> Result<()> {
    let current = list()?;
    let cost = enabled(123)?;
    let change = unit("token")?.with(Change::PROJECT_RATE_LIMIT, &cost)?;
    let changes = [&change];
    let choice = Review::Limits {
        current: &current,
        project: ok(ProjectId::new(PROJECT)),
        model: NAME,
        changes: &changes,
    };
    let cx = Case {
        intent: global().intent.inference(&choice),
        ..global()
    };
    let request = SetConsumptionLimits::request(NAME, PROJECT, &changes)?;
    global().rejects(&request, ContractError::Intent);
    cx.rejects(
        &SetConsumptionLimits::request(NAME, OTHER, &changes)?,
        ContractError::Scope,
    );
    cx.rejects(
        &SetConsumptionLimits::request("other-model", PROJECT, &changes)?,
        ContractError::Scope,
    );
    let other = unit("token")?.with(Change::PROJECT_RATE_LIMIT, &cost)?;
    cx.rejects(
        &SetConsumptionLimits::request(NAME, PROJECT, &[&other])?,
        ContractError::Intent,
    );
    let project_only = AccountScope::Project(ok(ProjectId::new(PROJECT)));
    Case {
        account: project_only,
        ..cx
    }
    .rejects(&request, ContractError::Scope);
    let missing = unit("token")?;
    let empty = Change::object()?;
    for (records, expected) in [
        (&[][..], ContractError::Value),
        (&[&change, &other][..], ContractError::Duplicate),
        (&[&missing][..], ContractError::Missing),
        (&[&empty][..], ContractError::Missing),
        (&[&change, &other, &missing][..], ContractError::Limit),
    ] {
        let reviewed = Review::Limits {
            current: &current,
            project: ok(ProjectId::new(PROJECT)),
            model: NAME,
            changes: records,
        };
        Case {
            intent: global().intent.inference(&reviewed),
            ..global()
        }
        .rejects(
            &SetConsumptionLimits::request(NAME, PROJECT, records)?,
            expected,
        );
    }
    for (setting, error) in [
        (enabled(5_000_001)?, ContractError::Value),
        (enabled(-1)?, ContractError::Value),
        (
            LimitInput::object()?.with(LimitInput::ENABLED, true)?,
            ContractError::Missing,
        ),
        (
            LimitInput::object()?.with(LimitInput::VALUE, 42)?,
            ContractError::Missing,
        ),
    ] {
        let edit = unit("token")?.with(Change::PROJECT_RATE_LIMIT, &setting)?;
        let records = [&edit];
        let reviewed = Review::Limits {
            current: &current,
            project: ok(ProjectId::new(PROJECT)),
            model: NAME,
            changes: &records,
        };
        Case {
            intent: global().intent.inference(&reviewed),
            ..global()
        }
        .rejects(
            &SetConsumptionLimits::request(NAME, PROJECT, &records)?,
            error,
        );
    }
    Ok(())
}

#[test]
fn scoped_consumption_pages_validate_tuples_and_units() -> Result<()> {
    let org_request =
        ListConsumptionLimits::request()?.with(ListConsumptionLimits::ORGANIZATION_ID, ORG)?;
    let cx = Case {
        account: org(),
        ..global()
    };
    let entry = row(TOKENS);
    let response = format!(
        r#"{{"consumption_limits":[{entry},{}],"total_count":"2"}}"#,
        entry.replace(PROJECT, OTHER)
    );
    let observed = cx.exchange(
        org_request,
        Method::Get,
        &format!("{PATH}?organization_id={ORG}"),
        None,
        &response,
    );
    assert_eq!(observed.page().map(Page::count), Some(2));
    let budget = enabled(42)?;
    let edit = unit("token")?.with(Change::USER_DAILY_BUDGET, &budget)?;
    let records = [&edit];
    let decision = Review::Limits {
        current: &observed,
        project: ok(ProjectId::new(PROJECT)),
        model: NAME,
        changes: &records,
    };
    let alternate = AccountScope::OrganizationProject {
        organization: ok(OrganizationId::new(ORG)),
        project: ok(ProjectId::new(OTHER)),
    };
    Case {
        account: alternate,
        intent: global().intent.inference(&decision),
        ..global()
    }
    .rejects(
        &SetConsumptionLimits::request(NAME, OTHER, &records)?,
        ContractError::Scope,
    );
    let one = ListConsumptionLimits::request()?.with(ListConsumptionLimits::PROJECT_ID, PROJECT)?;
    let both = ListConsumptionLimits::request()?
        .with(ListConsumptionLimits::PROJECT_ID, PROJECT)?
        .with(ListConsumptionLimits::ORGANIZATION_ID, ORG)?;
    global().rejects(
        &ListConsumptionLimits::request()?,
        ContractError::Combination,
    );
    global().rejects(&both, ContractError::Combination);
    Case {
        intent: Intent::default(),
        ..global()
    }
    .rejects(&one, ContractError::Intent);
    for broken in [
        row(""),
        row(&format!("{TOKENS},{TOKENS}")),
        entry.replace("token", "byte"),
        entry.replace("1000000", "6000000"),
        entry.replace("5000000", "-1"),
        entry.replace("1000000000", "9223372036854775808"),
        entry.replace(&format!("/models/{NAME}"), "/models/another"),
        entry.replace(
            &format!("/projects/{PROJECT}"),
            &format!("/projects/{OTHER}"),
        ),
        entry.replace("/consumption-limit", "/other"),
        entry.replace("scw.eu", "example.invalid"),
        entry.replace(ORG, OTHER),
    ] {
        malformed(global(), &one, &page("consumption_limits", &broken));
    }
    malformed(global(), &one, &response.replace(OTHER, PROJECT));
    malformed(global(), &one, &response);
    Ok(())
}
