use super::*;
use r::*;

const URI: &str = "https://collector.example.test:4318/v1/metrics";
const DD: &str = "https://datadoghq.eu";

pub(super) fn exporter() -> String {
    format!(
        r#"{{"id":"{EXPORT}","datasource_id":"{SOURCE}","region":"fr-par","name":"orders","description":"export","exported_products":["instance"],"status":"ready","otlp_destination":{{"endpoint":"{URI}","headers":{{"X-Custom":"redacted"}}}},"srn":"srn://cockpit.scw.eu/regions/fr-par/data-sources/{SOURCE}/exporters/{EXPORT}"}}"#
    )
}

fn plan<'a>(v: &'a View<'a, DataSource>) -> ExportPlan<'a> {
    ExportPlan {
        source: v,
        previous: None,
        name: "orders",
        target: ExportTarget::Otlp(URI, &["X-Custom"], true),
        products: Products::Only(&["instance"]),
    }
}

#[test]
fn explicit_export_target_products_updates_and_removal() -> Result<()> {
    let response = source("scaleway")?;
    let v = response.data()?;
    let new = plan(&v);
    let otlp = ExporterOTLPDestinationInput::object()?
        .with(ExporterOTLPDestinationInput::ENDPOINT, URI)?
        .with(
            ExporterOTLPDestinationInput::HEADERS,
            &[("X-Custom", "fixture")],
        )?;
    let req = CreateExporter::request(SOURCE, &["instance"], "orders")?
        .with(CreateExporter::OTLP_DESTINATION, &otlp)?
        .with(CreateExporter::DESCRIPTION, "export")?;
    let path = format!("{R}/exporters");
    let _=cx(&review::<CreateExporter>(Action::Export(&new))).exchange(
        req,Method::Post,&path,Some(&format!(r#"{{"datasource_id":"{SOURCE}","otlp_destination":{{"endpoint":"{URI}","headers":{{"X-Custom":"fixture"}}}},"exported_products":["instance"],"name":"orders","description":"export"}}"#)),&exporter());
    let _ = cx(&review::<ListExporters>(Action::Exports(&[&v]))).exchange(
        ListExporters::request(PROJECT)?
            .with(ListExporters::DATASOURCE_ID, SOURCE)?
            .with(ListExporters::PAGE, 1)?,
        Method::Get,
        &format!("{path}?project_id={PROJECT}&datasource_id={SOURCE}&page=1"),
        None,
        &page("exporters", &exporter()),
    );
    let detail = format!("{path}/{EXPORT}");
    let result = cx(&review::<GetExporter>(Action::GetExport(&v, id(EXPORT)))).exchange(
        GetExporter::request(EXPORT)?,
        Method::Get,
        &detail,
        None,
        &exporter(),
    );
    let old = result.data()?;
    let update = ExportPlan {
        previous: Some(&old),
        target: ExportTarget::Otlp(URI, &["X-Custom"], false),
        products: Products::CurrentAndFuture,
        ..new
    };
    let _ = cx(&review::<UpdateExporter>(Action::Export(&update))).exchange(
        UpdateExporter::request(EXPORT)?
            .with_null(UpdateExporter::DESCRIPTION)?
            .with(UpdateExporter::EXPORTED_PRODUCTS, &["all"])?,
        Method::Patch,
        &detail,
        Some(r#"{"description":null,"exported_products":["all"]}"#),
        &exporter()
            .replace("instance", "all")
            .replace(r#""export""#, r#""""#),
    );
    let _ = cx(&review::<DeleteExporter>(Action::RemoveExport(&v, &old))).exchange(
        DeleteExporter::request(EXPORT)?,
        Method::Delete,
        &detail,
        None,
        "",
    );
    Ok(())
}

#[test]
fn datadog_requires_a_site_and_a_fresh_key_not_a_control_token() -> Result<()> {
    let result = source("scaleway")?;
    let v = result.data()?;
    let plan = ExportPlan {
        target: ExportTarget::Datadog(DD, true),
        products: Products::CurrentAndFuture,
        ..plan(&v)
    };
    let conf = ExporterDatadogDestinationInput::object()?
        .with(ExporterDatadogDestinationInput::API_KEY, "fixture")?
        .with(ExporterDatadogDestinationInput::ENDPOINT, DD)?;
    let req = CreateExporter::request(SOURCE, &["all"], "orders")?
        .with(CreateExporter::DATADOG_DESTINATION, &conf)?;
    let _=cx(&review::<CreateExporter>(Action::Export(&plan))).exchange(
        req,Method::Post,&format!("{R}/exporters"),
        Some(&format!(r#"{{"datasource_id":"{SOURCE}","datadog_destination":{{"api_key":"fixture","endpoint":"{DD}"}},"exported_products":["all"],"name":"orders"}}"#)),
        &format!(r#"{{"id":"{EXPORT}","region":"fr-par","datasource_id":"{SOURCE}","name":"orders","status":"creating","exported_products":["all"],"datadog_destination":{{"endpoint":"{DD}","api_key":null}}}}"#));
    let keyless = ExporterDatadogDestinationInput::object()?
        .with(ExporterDatadogDestinationInput::ENDPOINT, DD)?;
    cx(&review::<CreateExporter>(Action::Export(&plan))).rejects(
        &CreateExporter::request(SOURCE, &["all"], "orders")?
            .with(CreateExporter::DATADOG_DESTINATION, &keyless)?,
        ContractError::Intent,
    );
    Ok(())
}

#[test]
fn prevent_forwarding_inherited_headers_and_destination_widening() -> Result<()> {
    let result = source("scaleway")?;
    let v = result.data()?;
    let detail = cx(&review::<GetExporter>(Action::GetExport(&v, id(EXPORT)))).exchange(
        GetExporter::request(EXPORT)?,
        Method::Get,
        &format!("{R}/exporters/{EXPORT}"),
        None,
        &exporter(),
    );
    let old = detail.data()?;
    let moved = "https://other.example.test";
    let p = ExportPlan {
        previous: Some(&old),
        target: ExportTarget::Otlp(moved, &["X-Custom"], false),
        ..plan(&v)
    };
    let endpoint = ExporterOTLPDestinationInput::object()?
        .with(ExporterOTLPDestinationInput::ENDPOINT, moved)?;
    cx(&review::<UpdateExporter>(Action::Export(&p))).rejects(
        &UpdateExporter::request(EXPORT)?.with(UpdateExporter::OTLP_DESTINATION, &endpoint)?,
        ContractError::Intent,
    );
    let original = ExportPlan {
        target: ExportTarget::Otlp(URI, &["X-Custom"], false),
        ..p
    };
    cx(&review::<UpdateExporter>(Action::Export(&original))).rejects(
        &UpdateExporter::request(EXPORT)?.with(UpdateExporter::EXPORTED_PRODUCTS, &["all"])?,
        ContractError::Scope,
    );
    for (url, key, value) in [
        ("https://u:fixture@example.test", "Custom", "x"),
        ("https://example.test/collect?token=fixture", "Custom", "x"),
        ("http://example.test", "Custom", "x"),
        (URI, "X-Auth-Token", "x"),
        (URI, "host", "x"),
        (URI, "Custom", "one\r\ntwo"),
    ] {
        let keys = [key];
        let policy = ExportPlan {
            target: ExportTarget::Otlp(url, &keys, true),
            ..plan(&v)
        };
        let fields = [(key, value)];
        let config = ExporterOTLPDestinationInput::object()?
            .with(ExporterOTLPDestinationInput::ENDPOINT, url)?
            .with(ExporterOTLPDestinationInput::HEADERS, &fields)?;
        cx(&review::<CreateExporter>(Action::Export(&policy))).rejects(
            &CreateExporter::request(SOURCE, &["instance"], "orders")?
                .with(CreateExporter::OTLP_DESTINATION, &config)?,
            ContractError::Value,
        );
    }
    Ok(())
}
