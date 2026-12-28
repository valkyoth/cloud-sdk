use super::*;
use r::*;

pub(super) fn config_row() -> String {
    let days = r#"{"min_days":1,"max_days":365,"default_days":31}"#;
    let rate = r#"{"min_value":"1","max_value":"5000","default_value":"1000"}"#;
    let series = r#"{"min_value":"1","max_value":"2000","default_value":"100"}"#;
    format!(
        r#"{{"custom_metrics_retention":{days},"custom_logs_retention":{days},"custom_traces_retention":{days},"product_metrics_retention":{days},"product_logs_retention":{days},"custom_metrics_ingestion_rate_limit_samples_per_second":{rate},"custom_metrics_max_series":{series},"custom_logs_ingestion_rate_limit_bytes_per_second":{rate},"custom_traces_ingestion_rate_limit_bytes_per_second":{rate}}}"#
    )
}

fn config() -> Result<ControlResponse<GetConfig>> {
    Ok(cx(&review::<GetConfig>(Action::Inspect)).exchange(
        GetConfig::request()?,
        Method::Get,
        &format!("{R}/config"),
        None,
        &config_row(),
    ))
}

#[test]
fn configure_source_defaults_then_patch_with_explicit_retention_loss() -> Result<()> {
    let conf = config()?;
    let limits = conf.data()?;
    let init = SourcePlan {
        config_region: Region::FrPar,
        config: &limits,
        previous: None,
        name: "orders",
        days: 31,
        limits: Limits::Metrics(1000, 100),
        discard_history: false,
    };
    let create = review::<CreateDataSource>(Action::Source(&init));
    let path = format!("{R}/data-sources");
    let result = cx(&create).exchange(
        CreateDataSource::request(PROJECT, "orders", "metrics", 31)?,
        Method::Post,
        &path,
        Some(&format!(
            r#"{{"project_id":"{PROJECT}","name":"orders","type":"metrics","retention_days":31}}"#
        )),
        &data_source("custom"),
    );
    let old = result.data()?;
    let new = SourcePlan {
        previous: Some(&old),
        days: 7,
        limits: Limits::Metrics(1000, 250),
        discard_history: true,
        ..init
    };
    let update = review::<UpdateDataSource>(Action::Source(&new));
    let series = DataSourceMetricsLimitsInput::object()?
        .with(DataSourceMetricsLimitsInput::MAX_SERIES, 250)?;
    let req = UpdateDataSource::request(SOURCE)?
        .with(UpdateDataSource::RETENTION_DAYS, 7)?
        .with(UpdateDataSource::METRICS_LIMITS, &series)?;
    let silent = SourcePlan {
        discard_history: false,
        ..new
    };
    cx(&review::<UpdateDataSource>(Action::Source(&silent))).rejects(&req, ContractError::Intent);
    cx(&update).rejects(&UpdateDataSource::request(SOURCE)?, ContractError::Missing);
    cx(&update).rejects(
        &UpdateDataSource::request(SOURCE)?.with_null(UpdateDataSource::RETENTION_DAYS)?,
        ContractError::Value,
    );
    let revised = data_source("custom")
        .replace("days\":31", "days\":7")
        .replace("series\":100", "series\":250");
    let _ = cx(&update).exchange(
        req,
        Method::Patch,
        &format!("{path}/{SOURCE}"),
        Some(r#"{"retention_days":7,"metrics_limits":{"max_series":250}}"#),
        &revised,
    );
    let page1=cx(&review::<ListDataSources>(Action::Inspect)).exchange(
        ListDataSources::request(PROJECT)?.with(ListDataSources::ORIGIN,"custom")?.with(ListDataSources::TYPES,&["metrics","logs"])?
            .with(ListDataSources::PAGE,1)?.with(ListDataSources::PAGE_SIZE,2)?.with(ListDataSources::ORDER_BY,"type_asc")?,
        Method::Get,&format!("{path}?project_id={PROJECT}&origin=custom&types=metrics&types=logs&page=1&page_size=2&order_by=type_asc"),None,&page("data_sources",&revised));
    assert_eq!(page1.page().and_then(Page::total), Some(1));
    let checked = source("custom")?;
    let view = checked.data()?;
    let _ = cx(&review::<DeleteDataSource>(Action::EraseSource(&view))).exchange(
        DeleteDataSource::request(SOURCE)?,
        Method::Delete,
        &format!("{path}/{SOURCE}"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn managed_retention_changes_preserve_reported_product_limits() -> Result<()> {
    let conf = config()?;
    let limits = conf.data()?;
    let current = source("scaleway")?;
    let old = current.data()?;
    let plan = SourcePlan {
        config_region: Region::FrPar,
        config: &limits,
        previous: Some(&old),
        name: "orders",
        days: 45,
        limits: Limits::Product(crate::endpoint::CockpitKind::Metrics),
        discard_history: false,
    };
    let approved = review::<UpdateDataSource>(Action::Source(&plan));
    let payload = r#"{"retention_days":45}"#;
    let path = format!("{R}/data-sources/{SOURCE}");
    let revised = data_source("scaleway").replace("days\":31", "days\":45");
    let request = UpdateDataSource::request(SOURCE)?.with(UpdateDataSource::RETENTION_DAYS, 45)?;
    super::failures::check(
        cx(&approved),
        &request,
        Method::Patch,
        &path,
        Some(payload),
        &revised.replace("series\":100", "series\":300"),
        false,
    )?;
    let _ = cx(&approved).exchange(request, Method::Patch, &path, Some(payload), &revised);
    Ok(())
}

#[test]
fn log_and_trace_rate_limits_use_distinct_input_models() -> Result<()> {
    let conf = config()?;
    let bounds = conf.data()?;
    let logs = DataSourceLogsLimitsInput::object()?.with(
        DataSourceLogsLimitsInput::INGESTION_RATE_LIMIT_BYTES_PER_SECOND,
        500,
    )?;
    let traces = DataSourceTracesLimitsInput::object()?.with(
        DataSourceTracesLimitsInput::INGESTION_RATE_LIMIT_BYTES_PER_SECOND,
        500,
    )?;
    for (kind, limits, request) in [
        (
            "logs",
            Limits::Logs(500),
            CreateDataSource::request(PROJECT, "orders", "logs", 7)?
                .with(CreateDataSource::LOGS_LIMITS, &logs)?,
        ),
        (
            "traces",
            Limits::Traces(500),
            CreateDataSource::request(PROJECT, "orders", "traces", 7)?
                .with(CreateDataSource::TRACES_LIMITS, &traces)?,
        ),
    ] {
        let plan = SourcePlan {
            config_region: Region::FrPar,
            config: &bounds,
            previous: None,
            name: "orders",
            days: 7,
            limits,
            discard_history: false,
        };
        let approved = review::<CreateDataSource>(Action::Source(&plan));
        let body = format!(
            r#"{{"project_id":"{PROJECT}","name":"orders","type":"{kind}","retention_days":7,"{kind}_limits":{{"ingestion_rate_limit_bytes_per_second":500}}}}"#
        );
        let reply = format!(
            r#"{{"id":"{SOURCE}","project_id":"{PROJECT}","name":"orders","url":"https://{SOURCE}.{kind}.cockpit.fr-par.scw.cloud","origin":"custom","type":"{kind}","retention_days":7,"region":"fr-par","synchronized_with_grafana":true,"{kind}_limits":{{"ingestion_rate_limit_bytes_per_second":"500"}}}}"#
        );
        let _ = cx(&approved).exchange(
            request,
            Method::Post,
            &format!("{R}/data-sources"),
            Some(&body),
            &reply,
        );
    }
    Ok(())
}

#[test]
fn wrong_kind_out_of_bounds_and_cross_region_evidence_fail_before_send() -> Result<()> {
    let conf = config()?;
    let bounds = conf.data()?;
    let plan = SourcePlan {
        config_region: Region::FrPar,
        config: &bounds,
        previous: None,
        name: "orders",
        days: 31,
        limits: Limits::Metrics(1000, 100),
        discard_history: false,
    };
    let logs = DataSourceLogsLimitsInput::object()?.with(
        DataSourceLogsLimitsInput::INGESTION_RATE_LIMIT_BYTES_PER_SECOND,
        500,
    )?;
    let req = CreateDataSource::request(PROJECT, "orders", "metrics", 31)?
        .with(CreateDataSource::LOGS_LIMITS, &logs)?;
    cx(&review::<CreateDataSource>(Action::Source(&plan)))
        .rejects(&req, ContractError::Combination);
    let huge = SourcePlan { days: 500, ..plan };
    let other = SourcePlan {
        config_region: Region::NlAms,
        ..plan
    };
    cx(&review::<CreateDataSource>(Action::Source(&other))).rejects(
        &CreateDataSource::request(PROJECT, "orders", "metrics", 31)?,
        ContractError::Scope,
    );
    cx(&review::<CreateDataSource>(Action::Source(&huge))).rejects(
        &CreateDataSource::request(PROJECT, "orders", "metrics", 500)?,
        ContractError::Value,
    );
    let managed = source("scaleway")?;
    let v = managed.data()?;
    cx(&review::<DeleteDataSource>(Action::EraseSource(&v)))
        .rejects(&DeleteDataSource::request(SOURCE)?, ContractError::Intent);
    let locality = Locality::Regional(Region::ItMil);
    let get = Review::new::<GetDataSource>(project(), locality, Action::Get(id(SOURCE)));
    let item = Case {
        locality,
        ..cx(&get)
    }
    .exchange(
        GetDataSource::request(SOURCE)?,
        Method::Get,
        &format!("/cockpit/v1/regions/it-mil/data-sources/{SOURCE}"),
        None,
        &data_source("external").replace("fr-par", "it-mil"),
    );
    let milan = item.data()?;
    cx(&review::<DeleteDataSource>(Action::EraseSource(&milan)))
        .rejects(&DeleteDataSource::request(SOURCE)?, ContractError::Scope);
    assert_eq!(
        Target::source(
            &milan,
            ok(ProjectId::new(PROJECT)),
            Region::ItMil,
            id(SOURCE),
            Grant::ReadMetrics
        )
        .err(),
        Some(ContractError::Scope)
    );
    Ok(())
}

#[test]
fn products_and_usage_have_distinct_quantities_and_collection_limits() -> Result<()> {
    let product = r#"{"name":"instance","display_name":"Instance","family_name":"Compute","resource_types":["server"],"available_metrics":["cpu_total"]}"#;
    let _ = cx(&review::<ListProducts>(Action::Inspect)).exchange(
        ListProducts::request()?
            .with(ListProducts::PAGE_SIZE, 3)?
            .with(ListProducts::ORDER_BY, "display_name_asc")?,
        Method::Get,
        &format!("{R}/products?page_size=3&order_by=display_name_asc"),
        None,
        &page("products_list", product),
    );
    let usage = review::<GetUsageOverview>(Action::Inspect);
    for invalid in ["0s", "-1s", "0.1s", "90000000s"] {
        cx(&usage).rejects(
            &GetUsageOverview::request(PROJECT)?.with(GetUsageOverview::INTERVAL, invalid)?,
            ContractError::Value,
        );
    }
    let _=cx(&usage).exchange(GetUsageOverview::request(PROJECT)?.with(GetUsageOverview::INTERVAL,"3600s")?,Method::Get,
        &format!("{R}/usage-overview?project_id={PROJECT}&interval=3600s"),None,
        &format!(r#"{{"scaleway_metrics_usage":{{"data_source_id":"{SOURCE}","project_id":"{PROJECT}","region":"fr-par","data_source_origin":"scaleway","data_source_type":"metrics","unit":"samples","interval":"3600s","quantity_over_interval":"123"}},"external_traces_usage":{{"data_source_id":null,"project_id":"{PROJECT}","region":"fr-par","data_source_origin":"external","data_source_type":"traces","unit":"bytes","interval":"3600s","quantity_over_interval":0}}}}"#));
    Ok(())
}
