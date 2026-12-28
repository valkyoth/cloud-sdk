use super::*;
use env::*;

const TODAY: &str = "2026-01-01T00:00:00Z";
const ROOT: &str = "/environmental-footprint/v1alpha1";

fn summary() -> Case<'static> {
    Case {
        intent: Intent::default().sensitive(),
        ..Case::default()
    }
}

#[test]
fn units_remain_decimal_and_impacts_stay_in_scope() -> Result<()> {
    use GetImpactData as Data;
    let case = Case {
        account: project(),
        ..summary()
    };
    let selected = [PROJECT];
    let request = || Data::request(ORG)?.with(Data::PROJECT_IDS, &selected[..]);
    let path = format!("{ROOT}/data/query?organization_id={ORG}&project_ids={PROJECT}");
    let unit = r#"{"kg_co2_equivalent":0.012340,"m3_water_usage":0.56}"#;
    let area = format!(
        r#"{{"region":"fr-par","total_region_impact":{unit},"zones":[{{"zone":"fr-par-1","total_zone_impact":{unit}}}]}}"#
    );
    let response = format!(
        r#"{{"start_date":"{TODAY}","end_date":"{WHEN}","total_impact":{unit},"projects":[{{"project_id":"{PROJECT}","total_project_impact":{unit},"regions":[{area}]}}]}}"#
    );
    let result = case.exchange(request()?, Method::Get, &path, None, &response);
    let total = result
        .data()?
        .get(ImpactDataResponse::TOTAL_IMPACT)?
        .required()?;
    assert!(
        total
            .get(Impact::KG_CO2_EQUIVALENT)?
            .required()?
            .inspect(|s| s == "0.012340")?
    );
    assert!(
        total
            .get(Impact::M3_WATER_USAGE)?
            .required()?
            .inspect(|s| s == "0.56")?
    );
    for bad in [
        response.replace(PROJECT, ORG),
        response.replace("0.56", "-0.01"),
        response.replace("kg_co2_equivalent", "g_co2_equivalent"),
        response.replace("fr-par-1", "nl-ams-1"),
        response.replace(TODAY, WHEN),
    ] {
        case.rejects_body(&request()?, &path, &bad);
    }
    case.rejects(&Data::request(ORG)?, ContractError::Scope);
    case.rejects(
        &Data::request(ORG)?.with(Data::PROJECT_IDS, &[PROJECT, EVENT][..])?,
        ContractError::Scope,
    );
    summary().rejects(
        &Data::request(ORG)?
            .with(Data::START_DATE, WHEN)?
            .with(Data::END_DATE, WHEN)?,
        ContractError::Value,
    );
    summary().rejects(
        &Data::request(ORG)?
            .with(Data::START_DATE, WHEN)?
            .with(Data::END_DATE, TODAY)?,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn inclusive_dates_match_exactly_one_available_period() -> Result<()> {
    use GetImpactReportAvailability as Dates;
    let request = || {
        Dates::request(ORG)?
            .with(Dates::START_DATE, TODAY)?
            .with(Dates::END_DATE, TODAY)
    };
    let time = "2026-01-01T00%3A00%3A00Z";
    let path = format!(
        "{ROOT}/reports/availability?organization_id={ORG}&start_date={time}&end_date={time}"
    );
    let body = format!(r#"{{"month_summary_reports":["{TODAY}"],"yearly_summary_reports":[]}}"#);
    let _ = summary().exchange(request()?, Method::Get, &path, None, &body);
    summary().rejects_body(&request()?, &path, &body.replace(TODAY, WHEN));
    summary().rejects_body(
        &request()?,
        &path,
        &body.replace(TODAY, &format!(r#"{TODAY}","{TODAY}"#)),
    );
    Ok(())
}

#[test]
fn approved_pdf_export_never_uses_the_filename_and_clears_caller_bytes() -> Result<()> {
    use DownloadImpactReport as Download;
    let selected = AuditReview::new::<Download>(
        ok(OrganizationId::new(ORG)),
        Locality::Global,
        AuditChange::Report(TODAY, "monthly"),
    )?;
    let case = Case {
        intent: Intent::default().sensitive().audit(&selected),
        ..Case::default()
    };
    case.rejects(
        &Download::request(ORG, TODAY, "yearly")?,
        ContractError::Intent,
    );
    let path = format!("{ROOT}/reports/download");
    let payload = format!(r#"{{"organization_id":"{ORG}","date":"{TODAY}","type":"monthly"}}"#);
    let reply = r#"{"content_type":"application/pdf","name":"inert.pdf","content":"JVBERi0xLjQK"}"#;
    let result = case.exchange(
        Download::request(ORG, TODAY, "monthly")?,
        Method::Post,
        &path,
        Some(&payload),
        reply,
    );
    let mut scratch = [0x55; 24];
    result.with_impact_pdf(&mut scratch, |b| assert_eq!(b, b"%PDF-1.4\n"))?;
    assert_eq!(scratch, [0; 24]);
    let mut short = [0x55; 3];
    assert!(
        result
            .with_impact_pdf(&mut short, |_| unreachable!("short buffer"))
            .is_err()
    );
    assert_eq!(short, [0; 3]);
    assert!(!format!("{result:?}").contains("JVBER"));
    Ok(())
}
