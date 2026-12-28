use super::*;
use adt::*;

#[test]
fn export_creation_listing_and_deletion_use_separate_authority() -> Result<()> {
    let bucket = "audit-storage";
    let config = ExportJobS3Input::object()?
        .with(ExportJobS3Input::BUCKET, bucket)?
        .with(ExportJobS3Input::REGION, "nl-ams")?
        .with(ExportJobS3Input::PREFIX, "reports/annual")?
        .with(ExportJobS3Input::PROJECT_ID, PROJECT)?;
    let selection = |project| AuditChange::Export {
        bucket: ok(BucketName::new(bucket)),
        region: Region::NlAms,
        project: Some(ok(ProjectId::new(project))),
        prefix: Some("reports/annual"),
    };
    let create = review::<CreateExportJob>(selection(PROJECT));
    let wrong = review::<CreateExportJob>(selection(ORG));
    let request = CreateExportJob::request(ORG, "reports", &config)?;
    change(&wrong).rejects(&request, ContractError::Intent);
    let path = format!("{TRAIL}/export-jobs");
    let payload = format!(
        r#""organization_id":"{ORG}","name":"reports","s3":{{"bucket":"audit-storage","region":"nl-ams","prefix":"reports/annual","project_id":"{PROJECT}"}}"#
    );
    let job = format!(r#"{{"id":"{EVENT}",{payload},"region":"fr-par"}}"#);
    let _ = change(&create).exchange(
        request,
        Method::Post,
        &path,
        Some(&format!("{{{payload}}}")),
        &job,
    );
    let body = format!(r#"{{"export_jobs":[{job}],"total_count":1}}"#);
    scoped().rejects_body(
        &ListExportJobs::request(ORG)?,
        &list_path("export-jobs"),
        &body.replace(ORG, EVENT),
    );
    let _ = scoped().exchange(
        ListExportJobs::request(ORG)?,
        Method::Get,
        &list_path("export-jobs"),
        None,
        &body,
    );
    let delete = review::<DeleteExportJob>(AuditChange::RemoveExport(ok(ResourceId::new(EVENT))));
    change(&delete).rejects(&DeleteExportJob::request(ORG)?, ContractError::Intent);
    let _ = change(&delete).exchange(
        DeleteExportJob::request(EVENT)?,
        Method::Delete,
        &format!("{path}/{EVENT}"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn cockpit_export_target_is_exact_and_freshly_approved() -> Result<()> {
    let path = format!("{TRAIL}/trails/{ORG}");
    let payload = format!(r#""cockpit":{{"target_project_id":"{PROJECT}"}}"#);
    let result = format!(r#"{{"organization_id":"{ORG}",{payload}}}"#);
    let _ = scoped().exchange(GetTrail::request(ORG)?, Method::Get, &path, None, &result);
    let target =
        TrailCockpitInput::object()?.with(TrailCockpitInput::TARGET_PROJECT_ID, PROJECT)?;
    let change_request = UpdateTrail::request(ORG, &target)?;
    let selected =
        |project| review::<UpdateTrail>(AuditChange::Cockpit(ok(ProjectId::new(project))));
    change(&selected(ORG)).rejects(&change_request, ContractError::Intent);
    let _ = change(&selected(PROJECT)).exchange(
        change_request,
        Method::Patch,
        &path,
        Some(&format!("{{{payload}}}")),
        &result,
    );
    Ok(())
}
