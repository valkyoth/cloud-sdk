use super::super::serverless_sqldb::v1alpha1::api::*;
use super::*;
use crate::identity::Region;
use alloc::{format, string::String};

const DATABASE: &str = "33333333-3333-4333-8333-333333333333";
const BACKUP: &str = "44444444-4444-4444-8444-444444444444";
const PATH: &str = "/serverless-sqldb/v1alpha1/regions/fr-par";
const VERSION: &str = r#"{"name":"16","region":"fr-par","srn":"srn://serverless-db.scw.eu/regions/fr-par/versions/16"}"#;
const SCALE: SqlReview<'static> = SqlReview::Scale {
    database: DATABASE,
    minimum: 0,
    maximum: 15,
};
fn create(version: Option<&'static str>) -> SqlReview<'static> {
    SqlReview::Create {
        account: project(),
        region: Region::FrPar,
        version,
        name: "catalog",
        minimum: 0,
        maximum: 15,
        source: Some(BACKUP),
    }
}

fn context() -> Case<'static> {
    Case {
        locality: Locality::Regional(Region::FrPar),
        account: project(),
        intent: Intent::default(),
    }
}

fn approved(review: SqlReview<'static>) -> Case<'static> {
    Case {
        intent: Intent::default().serverless_sql(review).sensitive(),
        ..context()
    }
}

fn db() -> String {
    format!(
        r#"{{"id":"{DATABASE}","organization_id":"{ORG}","project_id":"{PROJECT}","status":"ready","name":"catalog","cpu_min":0,"cpu_max":15,"cpu_current":0,"started":false,"region":"fr-par","srn":"srn://serverless-db.scw.eu/regions/fr-par/databases/{DATABASE}","version":{VERSION},"endpoint":"catalog.invalid"}}"#
    )
}

fn backup() -> String {
    format!(
        r#"{{"id":"{BACKUP}","organization_id":"{ORG}","project_id":"{PROJECT}","status":"ready","region":"fr-par","database_id":"{DATABASE}","download_url":"https://storage.invalid/presigned-backup","download_url_expires_at":"2026-03-04T06:10:30Z"}}"#
    )
}

#[test]
fn empty_catalog_reference_does_not_prove_a_resource_identity() -> Result<()> {
    let cx = Case {
        account: AccountScope::Unscoped,
        ..context()
    };
    let path = format!("{PATH}/versions");
    let page = r#"{"versions":[{"name":"16","srn":"","region":"fr-par"}],"total_count":1}"#;
    let result = cx.exchange(ListVersions::request()?, Method::Get, &path, None, page);
    assert_eq!(result.page().and_then(Page::total), Some(1));
    for bad in [
        page.replace("fr-par", "nl-ams"),
        page.replace(r#""srn":"""#, r#""srn":null"#),
        page.replace(r#""srn":"""#, r#""srn":" ""#),
        page.replace(
            r#""srn":"""#,
            r#""srn":"srn://serverless-db.scw.eu/regions/fr-par/versions/15""#,
        ),
    ] {
        cx.rejects_body(&ListVersions::request()?, &path, &bad);
    }
    let db_path = format!("{PATH}/databases/{DATABASE}");
    for reference in [
        String::from("srn://serverless-db.scw.eu/regions/fr-par/versions/16"),
        format!("srn://serverless-db.scw.eu/regions/fr-par/databases/{DATABASE}"),
    ] {
        context().rejects_body(
            &GetDatabase::request(DATABASE)?,
            &db_path,
            &db().replace(&reference, ""),
        );
    }
    Ok(())
}

#[test]
fn database_inventory_binds_project_filters_region_and_version() -> Result<()> {
    let cx = context();
    let _ = cx.exchange(
        ListVersions::request()?.with(ListVersions::VERSION, "16")?,
        Method::Get,
        &format!("{PATH}/versions?version=16"),
        None,
        &format!(r#"{{"versions":[{VERSION}],"total_count":1}}"#),
    );
    let _ = cx.exchange(
        ListDatabases::request(PROJECT)?
            .with(ListDatabases::PAGE, 1)?
            .with(ListDatabases::NAME, "a b")?,
        Method::Get,
        &format!("{PATH}/databases?project_id={PROJECT}&page=1&name=a%20b"),
        None,
        r#"{"databases":[],"total_count":0}"#,
    );
    let response = cx.exchange(
        GetDatabase::request(DATABASE)?,
        Method::Get,
        &format!("{PATH}/databases/{DATABASE}"),
        None,
        &db(),
    );
    assert_eq!(response.data()?.get(Database::CPU_MAX)?.required()?, 15);
    Ok(())
}

#[test]
fn review_creation_scaling_restore_and_permanent_removal() -> Result<()> {
    let path = format!("{PATH}/databases/{DATABASE}");
    let _ = approved(create(Some("16"))).exchange(
        CreateDatabase::request(PROJECT,"catalog",0,15)?.with(CreateDatabase::FROM_BACKUP_ID,BACKUP)?.with(CreateDatabase::VERSION,"16")?,
        Method::Post,&format!("{PATH}/databases"),Some(&format!(r#"{{"project_id":"{PROJECT}","name":"catalog","cpu_min":0,"cpu_max":15,"from_backup_id":"{BACKUP}","version":"16"}}"#)),&db());
    let _ = approved(SCALE).exchange(
        UpdateDatabase::request(DATABASE)?.with(UpdateDatabase::CPU_MIN, 0)?,
        Method::Patch,
        &path,
        Some(r#"{"cpu_min":0}"#),
        &db(),
    );
    let _ = approved(SqlReview::Restore {
        database: DATABASE,
        backup: BACKUP,
    })
    .exchange(
        RestoreDatabaseFromBackup::request(DATABASE, BACKUP)?,
        Method::Post,
        &format!("{path}/restore"),
        Some(&format!(r#"{{"backup_id":"{BACKUP}"}}"#)),
        &db(),
    );
    let _ = approved(SqlReview::Delete(DATABASE)).exchange(
        DeleteDatabase::request(DATABASE)?,
        Method::Delete,
        &path,
        None,
        &db(),
    );
    Ok(())
}

#[test]
fn backup_export_acknowledges_sensitive_result_without_following_it() -> Result<()> {
    let cx = Case {
        intent: Intent::default().sensitive(),
        ..context()
    };
    let _ = cx.exchange(
        ListDatabaseBackups::request(DATABASE)?,
        Method::Get,
        &format!("{PATH}/backups?database_id={DATABASE}"),
        None,
        &format!(r#"{{"backups":[{}],"total_count":1}}"#, backup()),
    );
    let _ = cx.exchange(
        GetDatabaseBackup::request(BACKUP)?,
        Method::Get,
        &format!("{PATH}/backups/{BACKUP}"),
        None,
        &backup(),
    );
    let response = approved(SqlReview::Export {
        database: DATABASE,
        backup: BACKUP,
    })
    .exchange(
        ExportDatabaseBackup::request(BACKUP)?,
        Method::Post,
        &format!("{PATH}/backups/{BACKUP}/export"),
        Some("{}"),
        &backup(),
    );
    assert!(!format!("{response:?}").contains("presigned-backup"));
    Ok(())
}

#[test]
fn review_cannot_be_substituted_or_silently_discarded() -> Result<()> {
    let cx = context();
    cx.rejects(&GetDatabaseBackup::request(BACKUP)?, ContractError::Intent);
    cx.rejects(&DeleteDatabase::request(DATABASE)?, ContractError::Intent);
    cx.rejects(&ListDatabases::request(BACKUP)?, ContractError::Scope);
    cx.rejects(&GetDatabase::request("other")?, ContractError::Value);
    cx.rejects(
        &ListVersions::request()?.with(ListVersions::VERSION, "16/other")?,
        ContractError::Value,
    );
    approved(SqlReview::Delete(BACKUP))
        .rejects(&DeleteDatabase::request(DATABASE)?, ContractError::Intent);
    approved(SqlReview::Restore {
        database: DATABASE,
        backup: BACKUP,
    })
    .rejects(
        &RestoreDatabaseFromBackup::request(DATABASE, DATABASE)?,
        ContractError::Intent,
    );
    approved(create(None)).rejects(
        &CreateDatabase::request(PROJECT, "catalog", 0, 15)?,
        ContractError::Intent,
    );
    approved(SCALE).rejects(&UpdateDatabase::request(DATABASE)?, ContractError::Missing);
    approved(SCALE).rejects(
        &UpdateDatabase::request(DATABASE)?.with_null(UpdateDatabase::CPU_MIN)?,
        ContractError::Value,
    );
    approved(SCALE).rejects(
        &UpdateDatabase::request(DATABASE)?.with(UpdateDatabase::CPU_MIN, 1)?,
        ContractError::Intent,
    );
    for (minimum, maximum, error) in [
        (2, 1, ContractError::Combination),
        (0, 0, ContractError::Combination),
        (0, 16, ContractError::Limit),
        (1, u32::MAX, ContractError::Limit),
    ] {
        approved(SqlReview::Scale {
            database: DATABASE,
            minimum,
            maximum,
        })
        .rejects(
            &UpdateDatabase::request(DATABASE)?.with(UpdateDatabase::CPU_MAX, maximum)?,
            error,
        );
    }
    Ok(())
}

#[test]
fn create_requires_the_reviewed_account_region_and_version() -> Result<()> {
    let request = |project| {
        CreateDatabase::request(project, "catalog", 0, 15)?
            .with(CreateDatabase::FROM_BACKUP_ID, BACKUP)
    };
    let pinned = request(PROJECT)?.with(CreateDatabase::VERSION, "16")?;
    let review = create(Some("16"));
    approved(review).rejects(&request(PROJECT)?, ContractError::Intent);
    approved(create(None)).rejects(&pinned, ContractError::Intent);
    approved(create(Some("15"))).rejects(&pinned, ContractError::Intent);
    let mut elsewhere = review;
    let SqlReview::Create { region, .. } = &mut elsewhere else {
        return Err(ContractError::Intent);
    };
    *region = Region::NlAms;
    approved(elsewhere).rejects(&pinned, ContractError::Scope);
    for (org, project) in [(ORG, DATABASE), (BACKUP, PROJECT)] {
        let account = AccountScope::OrganizationProject {
            organization: ok(OrganizationId::new(org)),
            project: ok(ProjectId::new(project)),
        };
        Case {
            account,
            ..approved(review)
        }
        .rejects(
            &request(project)?.with(CreateDatabase::VERSION, "16")?,
            ContractError::Scope,
        );
    }
    let _ = approved(create(None)).exchange(
        request(PROJECT)?, Method::Post, &format!("{PATH}/databases"),
        Some(&format!(r#"{{"project_id":"{PROJECT}","name":"catalog","cpu_min":0,"cpu_max":15,"from_backup_id":"{BACKUP}"}}"#)),
        &db());
    Ok(())
}

#[test]
fn replies_are_scoped_even_inside_pages_and_srn_aliases() -> Result<()> {
    let cx = context();
    let get = GetDatabase::request(DATABASE)?;
    let path = format!("{PATH}/databases/{DATABASE}");
    let valid = db();
    for reply in [
        valid.replace(ORG, PROJECT),
        valid.replace(PROJECT, ORG),
        valid.replace("fr-par", "nl-ams"),
        valid.replace(DATABASE, BACKUP),
        valid.replace("/databases/", "/backups/"),
        valid.replace(
            &format!("/databases/{DATABASE}"),
            &format!("/databases/{BACKUP}"),
        ),
        valid.replace("cpu_min\":0", "cpu_min\":16"),
        valid.replace("cpu_current\":0", "cpu_current\":16"),
    ] {
        cx.rejects_body(&get, &path, &reply);
    }
    let cx = Case {
        intent: Intent::default().sensitive(),
        ..cx
    };
    for rows in [
        backup().replace(DATABASE, BACKUP),
        backup().replace(PROJECT, ORG),
        format!("{0},{0}", backup()),
    ] {
        cx.rejects_body(
            &ListDatabaseBackups::request(DATABASE)?,
            &format!("{PATH}/backups?database_id={DATABASE}"),
            &format!(r#"{{"backups":[{rows}],"total_count":2}}"#),
        );
    }
    Ok(())
}

#[test]
fn export_and_scale_results_must_match_the_reviewed_resource_and_limits() -> Result<()> {
    use schema::Source;
    let cx = approved(SqlReview::Export {
        database: DATABASE,
        backup: BACKUP,
    });
    let export = ExportDatabaseBackup::request(BACKUP)?;
    let subject = intent::Subject {
        destination: cx.client::<ExportDatabaseBackup>(&[]).destination(),
        fields: &export.values,
        intent: cx.intent,
    };
    subject.check(&ExportDatabaseBackup::SPEC)?;
    let wrong = backup().replace(DATABASE, PROJECT);
    assert_eq!(
        subject.check_result(
            &ExportDatabaseBackup::SPEC,
            &crate::wire::json::decode(wrong.as_bytes(), 4096)?
        ),
        Err(ContractError::Scope)
    );
    let cx = approved(SCALE);
    let scale = UpdateDatabase::request(DATABASE)?.with(UpdateDatabase::CPU_MIN, 0)?;
    let subject = intent::Subject {
        destination: cx.client::<UpdateDatabase>(&[]).destination(),
        fields: &scale.values,
        intent: cx.intent,
    };
    subject.check(&UpdateDatabase::SPEC)?;
    let wrong = db().replace("cpu_max\":15", "cpu_max\":14");
    assert_eq!(
        subject.check_result(
            &UpdateDatabase::SPEC,
            &crate::wire::json::decode(wrong.as_bytes(), 4096)?
        ),
        Err(ContractError::Scope)
    );
    Ok(())
}
