use super::super::account::v3::{contract::*, project::*};
use super::super::annotations::v1::api::*;
use super::super::search::v1alpha1::api::{Resource, SearchResources, SearchResourcesResponse};
use super::*;
use alloc::format;

fn account_case() -> Case<'static> {
    Case {
        intent: Intent::default().sensitive(),
        ..Case::default()
    }
}

fn project_case() -> Case<'static> {
    Case {
        account: project(),
        ..account_case()
    }
}

#[test]
fn projects_crud_uses_exact_organization_scoped_wire() -> Result<()> {
    let cx = project_case();
    let item = format!(r#"{{"id":"{PROJECT}","organization_id":"{ORG}","name":"Example"}}"#);
    let list = ListProjects::request(ORG)?
        .with(ListProjects::PAGE_SIZE, 2)?
        .with(ListProjects::PROJECT_IDS, &[PROJECT])?;
    let result = cx.exchange(
        list,
        Method::Get,
        &format!("/account/v3/projects?organization_id={ORG}&page_size=2&project_ids={PROJECT}"),
        None,
        &format!(r#"{{"projects":[{item}],"total_count":1}}"#),
    );
    assert_eq!(result.page().and_then(Page::total), Some(1));
    let projects = result
        .data()?
        .get(ListProjectsResponse::PROJECTS)?
        .required()?;
    let first = projects.iter().next().ok_or(ContractError::Missing)??;
    assert!(
        first
            .get(Project::ID)?
            .required()?
            .inspect(|id| id == PROJECT)?
    );
    let _ = account_case().exchange(
        CreateProject::request("Example", ORG)?,
        Method::Post,
        "/account/v3/projects",
        Some(&format!(
            r#"{{"name":"Example","organization_id":"{ORG}"}}"#
        )),
        &item,
    );
    let path = format!("/account/v3/projects/{PROJECT}");
    let _ = cx.exchange(
        GetProject::request(PROJECT)?,
        Method::Get,
        &path,
        None,
        &item,
    );
    let _ = cx.exchange(
        UpdateProject::request(PROJECT)?.with(UpdateProject::NAME, "Example")?,
        Method::Patch,
        &path,
        Some(r#"{"name":"Example"}"#),
        &item,
    );
    let other = QualificationOtherUseCaseInput::object()?;
    let qualification =
        QualificationInput::object()?.with(QualificationInput::OTHER_USE_CASE, &other)?;
    let _ = cx.exchange(
        SetProjectQualification::request(PROJECT, &qualification)?,
        Method::Post,
        &format!("{path}/project-qualification"),
        Some(r#"{"qualification":{"other_use_case":{}}}"#),
        &format!(r#"{{"project_id":"{PROJECT}"}}"#),
    );
    Ok(())
}

#[test]
fn project_removal_requires_independent_confirmation_of_id_and_blast_radius() -> Result<()> {
    let scope = project_case();
    let project = ok(ProjectId::new(PROJECT));
    let empty = Case {
        intent: scope.intent.remove_project(ProjectRemoval::Empty(project)),
        ..scope
    };
    let all = Case {
        intent: scope.intent.remove_project(ProjectRemoval::WithResources {
            id: project,
            name: "Example",
        }),
        ..scope
    };
    let simple = DeleteProject::request(PROJECT)?;
    let full = DeleteProjectWithResources::request(PROJECT, "Example")?;
    scope.rejects(&simple, ContractError::Intent);
    scope.rejects(&full, ContractError::Intent);
    empty.rejects(&full, ContractError::Intent);
    all.rejects(&simple, ContractError::Intent);
    all.rejects(
        &DeleteProjectWithResources::request(PROJECT, "Unrelated")?,
        ContractError::Intent,
    );
    let default = Case {
        account: AccountScope::OrganizationProject {
            organization: ok(OrganizationId::new(ORG)),
            project: ok(ProjectId::new(ORG)),
        },
        intent: scope
            .intent
            .remove_project(ProjectRemoval::Empty(ok(ProjectId::new(ORG)))),
        ..scope
    };
    default.rejects(&DeleteProject::request(ORG)?, ContractError::Intent);
    let path = format!("/account/v3/projects/{PROJECT}");
    let _ = empty.exchange(simple, Method::Delete, &path, None, "");
    let _ = all.exchange(
        full,
        Method::Post,
        &format!("{path}/delete-with-resources"),
        Some(r#"{"project_name":"Example"}"#),
        &format!(r#"{{"id":"{PROJECT}","organization_id":"{ORG}","name":"Example"}}"#),
    );
    Ok(())
}

#[test]
fn contract_reads_and_signatures_require_independent_intent() -> Result<()> {
    let read = account_case();
    let approved = Case {
        intent: read.intent.accept_contract(),
        ..read
    };
    let base = "/account/v3/contract-signatures";
    let srn = format!("srn://account.scw.eu/contract-signatures/{PROJECT}");
    let signature = format!(r#"{{"id":"{PROJECT}","organization_id":"{ORG}","srn":"{srn}"}}"#);
    let page = format!(r#"{{"total_count":"1","contract_signatures":[{signature}]}}"#);
    let listing = format!("{base}?organization_id={ORG}");
    let list = ListContractSignatures::request(ORG)?;
    for mismatched in [
        page.replace(&srn, &srn.replace(PROJECT, ORG)),
        page.replace("contract-signatures", "projects"),
        page.replace(".scw.eu/", ".invalid/"),
    ] {
        read.rejects_body(&list, &listing, &mismatched);
    }
    let _ = read.exchange(list, Method::Get, &listing, None, &page);
    let create = CreateContractSignature::request("global", "terms", false, ORG)?;
    read.rejects(&create, ContractError::Intent);
    let _=approved.exchange(create,Method::Post,base,
        Some(&format!(r#"{{"contract_type":"global","contract_name":"terms","validated":false,"organization_id":"{ORG}"}}"#)),&signature);
    let _ = read.exchange(
        CheckContractSignature::request(ORG, "global", "terms")?,
        Method::Post,
        &format!("{base}/check"),
        Some(&format!(
            r#"{{"organization_id":"{ORG}","contract_type":"global","contract_name":"terms"}}"#
        )),
        r#"{"created":true,"validated":false}"#,
    );
    let download = DownloadContractSignature::request(PROJECT)?;
    Case::default().rejects(&download, ContractError::Intent);
    let _ = read.exchange(
        download,
        Method::Get,
        &format!("{base}/{PROJECT}/download"),
        None,
        r#"{"content":"YQ=="}"#,
    );
    let validate = ValidateContractSignature::request(PROJECT)?;
    read.rejects(&validate, ContractError::Intent);
    let _ = approved.exchange(
        validate,
        Method::Post,
        &format!("{base}/{PROJECT}/validate"),
        Some("{}"),
        &signature,
    );
    Ok(())
}

#[test]
fn annotations_bind_keys_values_and_target_resource() -> Result<()> {
    let cx = account_case();
    let base = "/annotations/v1";
    let key = format!(r#"{{"id":"{ORG}"}}"#);
    let value = format!(r#"{{"id":"{PROJECT}","key_id":"{ORG}"}}"#);
    let srn = "srn://object.scw.eu/buckets/archive";
    let binding = format!(r#"{{"id":"{ORG}","value":{value},"target_srn":"{srn}"}}"#);
    let _ = cx.exchange(
        ListAllKeysAndValues::request(ORG)?,
        Method::Get,
        &format!("{base}/all-keys-and-values?organization_id={ORG}"),
        None,
        &format!(r#"{{"keys":[{key}]}}"#),
    );
    let _ = cx.exchange(
        ListKeys::request(ORG)?,
        Method::Get,
        &format!("{base}/keys?organization_id={ORG}"),
        None,
        &format!(r#"{{"keys":[{key}],"total_count":1}}"#),
    );
    let _ = cx.exchange(
        CreateKey::request(ORG, "cost")?,
        Method::Post,
        &format!("{base}/keys"),
        Some(&format!(r#"{{"organization_id":"{ORG}","name":"cost"}}"#)),
        &key,
    );
    let path = format!("{base}/keys/{ORG}");
    let _ = cx.exchange(GetKey::request(ORG)?, Method::Get, &path, None, &key);
    let _ = cx.exchange(
        UpdateKey::request(ORG)?.with(UpdateKey::NAME, "usage")?,
        Method::Patch,
        &path,
        Some(r#"{"name":"usage"}"#),
        &key,
    );
    let _ = cx.exchange(DeleteKey::request(ORG)?, Method::Delete, &path, None, "");
    let _ = cx.exchange(
        ListValues::request(ORG)?.with(ListValues::KEY_ID, ORG)?,
        Method::Get,
        &format!("{base}/values?organization_id={ORG}&key_id={ORG}"),
        None,
        &format!(r#"{{"values":[{value}],"total_count":1}}"#),
    );
    let _ = cx.exchange(
        CreateValue::request(ORG, "one")?,
        Method::Post,
        &format!("{base}/values"),
        Some(&format!(r#"{{"key_id":"{ORG}","name":"one"}}"#)),
        &value,
    );
    let path = format!("{base}/values/{PROJECT}");
    let _ = cx.exchange(
        GetValue::request(PROJECT)?,
        Method::Get,
        &path,
        None,
        &value,
    );
    let _ = cx.exchange(
        UpdateValue::request(PROJECT)?.with(UpdateValue::NAME, "two")?,
        Method::Patch,
        &path,
        Some(r#"{"name":"two"}"#),
        &value,
    );
    let _ = cx.exchange(
        DeleteValue::request(PROJECT)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    let _ = cx.exchange(
        ListBindings::request(ORG)?.with(ListBindings::VALUE_ID, PROJECT)?,
        Method::Get,
        &format!("{base}/bindings?organization_id={ORG}&value_id={PROJECT}"),
        None,
        &format!(r#"{{"bindings":[{binding}],"total_count":1}}"#),
    );
    let _ = cx.exchange(
        CreateBinding::request(srn, PROJECT)?,
        Method::Post,
        &format!("{base}/bindings"),
        Some(&format!(
            r#"{{"target_srn":"{srn}","value_id":"{PROJECT}"}}"#
        )),
        &binding,
    );
    let _ = cx.exchange(
        DeleteBinding::request(ORG)?,
        Method::Delete,
        &format!("{base}/bindings/{ORG}"),
        None,
        "",
    );
    Ok(())
}

fn resource_text(
    response: &ControlResponse<SearchResources>,
    field: Field<Resource, Text>,
) -> Result<impl ExactSizeIterator<Item = Result<Observed<'_>>>> {
    Ok(response
        .data()?
        .get(SearchResourcesResponse::RESOURCES)?
        .required()?
        .iter()
        .map(move |item| item?.get(field)?.required()))
}

#[test]
fn search_escapes_filters_and_binds_the_page() -> Result<()> {
    let selected = ["sbs_volume", "k8s_cluster"];
    let request = SearchResources::request("q &%?", ORG)?
        .with(SearchResources::PROJECT_IDS, &[PROJECT])?
        .with(SearchResources::TYPES, &selected)?
        .with(SearchResources::LOCALITIES, &["nl-ams-1", "nl-ams"])?;
    let path = format!(
        "/search/v1alpha1/resources?query=q%20%26%25%3F&organization_id={ORG}&project_ids={PROJECT}\
         &types=sbs_volume&types=k8s_cluster&localities=nl-ams-1&localities=nl-ams"
    );
    let payload = format!(
        r#"{{"resources":[
            {{"id":"33333333-3333-4333-8333-333333333333","name":"disk","organization_id":"{ORG}",
              "project_id":"{PROJECT}","type":"sbs_volume","zone":"nl-ams-1",
              "created_at":"2026-10-09T11:54:21.593179Z","updated_at":"2026-10-09T11:54:22.438089Z"}},
            {{"id":"44444444-4444-4444-8444-444444444444","name":"cluster","organization_id":"{ORG}",
              "project_id":"{PROJECT}","type":"k8s_cluster","region":"nl-ams"}}
        ],"next_page_token":""}}"#
    );
    let result = project_case().exchange(request, Method::Get, &path, None, &payload);
    assert_eq!(result.page().map(Page::count), Some(2));
    let types = resource_text(&result, Resource::TYPE_)?;
    assert_eq!(types.len(), selected.len());
    for (kind, expected) in types.zip(selected) {
        assert!(kind?.inspect(|value| value == expected)?);
    }
    Ok(())
}

#[test]
fn search_filter_choices_describe_each_item() -> Result<()> {
    let types = SearchResources::TYPES.choices();
    assert_eq!(types, Resource::TYPE_.choices());
    assert!(types.contains(&"sbs_volume"));
    assert!(SearchResources::LOCALITIES.choices().is_empty());
    let invalid = SearchResources::request("node", ORG)?
        .with(SearchResources::TYPES, &["sbs_volume", "not_a_type"])?;
    account_case().rejects(&invalid, ContractError::Value);
    Ok(())
}

#[test]
fn wrong_scope_missing_filter_and_conflicting_assignments_fail_locally() -> Result<()> {
    let cx = project_case();
    cx.rejects(&GetProject::request(ORG)?, ContractError::Scope);
    cx.rejects(&ListProjects::request(ORG)?, ContractError::Scope);
    cx.rejects(&SearchResources::request("x", ORG)?, ContractError::Scope);
    cx.rejects(
        &ListProjects::request(ORG)?.with(ListProjects::PROJECT_IDS, &[PROJECT, ORG])?,
        ContractError::Scope,
    );
    cx.rejects(&UpdateProject::request(PROJECT)?, ContractError::Missing);
    cx.rejects(&CreateProject::request("name", ORG)?, ContractError::Scope);
    account_case().rejects(
        &ListKeys::request(ORG)?.with(ListKeys::PAGE_SIZE, 101)?,
        ContractError::Limit,
    );
    assert_eq!(
        ListKeys::request(ORG)?
            .with(ListKeys::ORGANIZATION_ID, ORG)
            .err(),
        Some(ContractError::Duplicate)
    );
    assert!(GetProject::request("../bad").is_err());
    assert!(GetProject::route(Locality::Zonal(crate::identity::Zone::FrPar1)).is_err());
    Ok(())
}
