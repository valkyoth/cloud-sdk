use super::*;
use g::*;

fn decision<O: Operation>(a: Action<'_>) -> Review<'_> {
    Review::new::<O>(project(), Locality::Global, a)
}

fn global<'a>(r: &'a Review<'a>) -> Case<'a> {
    Case {
        locality: Locality::Global,
        ..cx(r)
    }
}

#[test]
fn dashboards_require_a_project_owned_iam_host_and_separate_sync() -> Result<()> {
    let url = format!("https://{PROJECT}.dashboard.cockpit.scaleway.com");
    let _=global(&decision::<GetGrafana>(Action::Inspect)).exchange(GetGrafana::request(PROJECT)?,Method::Get,
        &format!("/cockpit/v1/grafana?project_id={PROJECT}"),None,
        &format!(r#"{{"grafana_url":"{url}","project_id":"{PROJECT}","grafana_org_id":"3","srn":"srn://cockpit.scw.eu/projects/{PROJECT}/grafana"}}"#));
    let dashboard = format!(
        r#"{{"name":"instance","title":"Instance","url":"{url}/d/instance/instance","tags":["compute"],"variables":["zone"]}}"#
    );
    let list=global(&decision::<ListGrafanaProductDashboards>(Action::Inspect)).exchange(
        ListGrafanaProductDashboards::request(PROJECT)?.with(ListGrafanaProductDashboards::PAGE,1)?.with(ListGrafanaProductDashboards::PAGE_SIZE,4)?.with(ListGrafanaProductDashboards::TAGS,&["compute"])?,
        Method::Get,&format!("/cockpit/v1/grafana/product-dashboards?project_id={PROJECT}&page=1&page_size=4&tags=compute"),
        None,&page("dashboards",&dashboard));
    assert_eq!(list.page().and_then(Page::total), Some(1));
    let _ = global(&decision::<GetGrafanaProductDashboard>(Action::Dashboard(
        "instance",
    )))
    .exchange(
        GetGrafanaProductDashboard::request("instance", PROJECT)?,
        Method::Get,
        &format!("/cockpit/v1/grafana/product-dashboards/instance?project_id={PROJECT}"),
        None,
        &dashboard,
    );
    let req = SyncGrafanaDataSources::request(PROJECT)?;
    global(&decision::<SyncGrafanaDataSources>(Action::Inspect))
        .rejects(&req, ContractError::Intent);
    let _ = global(&decision::<SyncGrafanaDataSources>(Action::SyncAll)).exchange(
        req,
        Method::Post,
        "/cockpit/v1/grafana/sync-data-sources",
        Some(&format!(r#"{{"project_id":"{PROJECT}"}}"#)),
        "",
    );
    Ok(())
}

#[test]
fn legacy_plans_compare_the_selected_quote_with_each_returned_amount() -> Result<()> {
    let row = r#"{"name":"premium","retention_metrics_interval":"2678400s","retention_logs_interval":"604800s","retention_traces_interval":"604800s","sample_ingestion_price":2,"logs_ingestion_price":4,"traces_ingestion_price":5,"monthly_price":6}"#;
    let req = ListPlans::request()?.with(ListPlans::ORDER_BY, "name_asc")?;
    let list = decision::<ListPlans>(Action::Inspect);
    global(&list).rejects(&req, ContractError::Intent);
    let result = global(&list.legacy()).exchange(
        req,
        Method::Get,
        "/cockpit/v1/plans?order_by=name_asc",
        None,
        &page("plans", row),
    );
    let plans = result.data()?.get(ListPlansResponse::PLANS)?.required()?;
    let plan = plans.iter().next().ok_or(ContractError::Missing)??;
    let _ = global(&decision::<GetCurrentPlan>(Action::Inspect).legacy()).exchange(
        GetCurrentPlan::request(PROJECT)?,
        Method::Get,
        &format!("/cockpit/v1/current-plan?project_id={PROJECT}"),
        None,
        row,
    );
    let r = decision::<SelectPlan>(Action::Plan(&plan)).legacy();
    global(&r).rejects(&SelectPlan::request(PROJECT, "free")?, ContractError::Scope);
    let _ = global(&r).exchange(
        SelectPlan::request(PROJECT, "premium")?,
        Method::Patch,
        "/cockpit/v1/plans",
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","plan_name":"premium"}}"#
        )),
        row,
    );
    Ok(())
}

#[test]
fn legacy_credentials_are_not_data_plane_grants() -> Result<()> {
    let row = r#"{"id":21,"login":"reader","role":"viewer","password":null}"#;
    let issued = row.replace("null", r#""fixture-only""#);
    let r = decision::<CreateGrafanaUser>(Action::GrafanaUser("reader", Role::Viewer)).legacy();
    global(&r).rejects(
        &CreateGrafanaUser::request(PROJECT, "reader", "editor")?,
        ContractError::Scope,
    );
    global(&decision::<CreateGrafanaUser>(Action::GrafanaUser("Admin", Role::Editor)).legacy())
        .rejects(
            &CreateGrafanaUser::request(PROJECT, "Admin", "editor")?,
            ContractError::Value,
        );
    let create = global(&r).exchange(
        CreateGrafanaUser::request(PROJECT, "reader", "viewer")?,
        Method::Post,
        "/cockpit/v1/grafana/users",
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","login":"reader","role":"viewer"}}"#
        )),
        &issued,
    );
    let secret = create.into_grafana_password(21, "reader")?;
    assert_eq!(format!("{secret:?}"), "OneTimeSecret([redacted])");
    secret.deliver(|bytes| bytes.with_secret(|x| assert_eq!(x, b"fixture-only")));
    let response = global(&decision::<ListGrafanaUsers>(Action::Inspect).legacy()).exchange(
        ListGrafanaUsers::request(PROJECT)?
            .with(ListGrafanaUsers::PAGE_SIZE, 1)?
            .with(ListGrafanaUsers::ORDER_BY, "login_desc")?,
        Method::Get,
        &format!("/cockpit/v1/grafana/users?page_size=1&order_by=login_desc&project_id={PROJECT}"),
        None,
        &page("grafana_users", row),
    );
    let users = response
        .data()?
        .get(ListGrafanaUsersResponse::GRAFANA_USERS)?
        .required()?;
    let old = users.iter().next().ok_or(ContractError::Missing)??;
    let existing = Action::ExistingUser(ok(ProjectId::new(PROJECT)), &old);
    let wrong = Action::ExistingUser(ok(ProjectId::new(OTHER)), &old);
    global(&decision::<ResetGrafanaUserPassword>(wrong).legacy()).rejects(
        &ResetGrafanaUserPassword::request(21, PROJECT)?,
        ContractError::Scope,
    );
    global(&decision::<DeleteGrafanaUser>(wrong).legacy()).rejects(
        &DeleteGrafanaUser::request(21, PROJECT)?,
        ContractError::Scope,
    );
    let reset = global(&decision::<ResetGrafanaUserPassword>(existing).legacy()).exchange(
        ResetGrafanaUserPassword::request(21, PROJECT)?,
        Method::Post,
        "/cockpit/v1/grafana/users/21/reset-password",
        Some(&format!(r#"{{"project_id":"{PROJECT}"}}"#)),
        &issued,
    );
    assert_eq!(
        reset.into_grafana_password(22, "reader").err(),
        Some(ContractError::Scope)
    );
    let _ = global(&decision::<DeleteGrafanaUser>(existing).legacy()).exchange(
        DeleteGrafanaUser::request(21, PROJECT)?,
        Method::Delete,
        &format!("/cockpit/v1/grafana/users/21?project_id={PROJECT}"),
        None,
        "",
    );
    Ok(())
}
