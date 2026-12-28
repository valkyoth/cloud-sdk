use super::*;
use crate::wire::json::decode;
const DOC: &str = "current-state";
const TWIN: &str = "meter-17";

fn twin() -> ResourceName<'static> {
    ok(ResourceName::new(TWIN))
}

fn name() -> ResourceName<'static> {
    ok(ResourceName::new(DOC))
}

fn beta<'a>(r: &'a Review<'a>) -> Case<'a> {
    let cx = cx(r);
    Case {
        intent: cx.intent.experimental(),
        ..cx
    }
}

pub(super) fn document() -> String {
    format!(
        r#"{{"twin_id":"{TWIN}","document_name":"{DOC}","version":8,"data":{{"ok":true,"state":{{"range":[1,null,3],"drop":1}}}}}}"#
    )
}

#[test]
fn explicit_beta_json_merge_and_deletion_scopes() -> Result<()> {
    let base = format!("{BASE}/twins/{TWIN}");
    let listing = approved::<ListTwinDocuments>(Action::ListDocuments(twin()));
    let list = ListTwinDocuments::request(TWIN)?;
    cx(&listing).rejects(&list, ContractError::Intent);
    let response = beta(&listing).exchange(
        list,
        Method::Get,
        &base,
        None,
        r#"{"documents":[{"document_name":"current-state"}]}"#,
    );
    assert!(response.page().is_none());
    let path = format!("{base}/documents/{DOC}");
    let read = approved::<GetTwinDocument>(Action::ReadDocument(twin(), name()));
    let prior = beta(&read).exchange(
        GetTwinDocument::request(TWIN, DOC)?,
        Method::Get,
        &path,
        None,
        &document(),
    );
    let status = decode(b"true", 16)?;
    let state = decode(br#"{"range":[1,null,3],"drop":1}"#, 128)?;
    let data = [("state", &state), ("ok", &status)];
    let put = approved::<PutTwinDocument>(Action::WriteDocument(twin(), name(), 7));
    let _ = beta(&put).exchange(
        PutTwinDocument::request(TWIN, DOC, &data)?.with(PutTwinDocument::VERSION, 7)?,
        Method::Put,
        &path,
        Some(r#"{"version":7,"data":{"ok":true,"state":{"range":[1,null,3],"drop":1}}}"#),
        &document(),
    );
    let patch = approved::<PatchTwinDocument>(Action::WriteDocument(twin(), name(), 8));
    let state = decode(br#"{"drop":null,"range":[4,null]}"#, 128)?;
    let delta = [("state", &state)];
    let _ = beta(&patch).exchange(
        PatchTwinDocument::request(TWIN, DOC, 8, &delta)?,
        Method::Patch,
        &path,
        Some(r#"{"version":8,"data":{"state":{"drop":null,"range":[4,null]}}}"#),
        &document()
            .replace("[1,null,3],\"drop\":1", "[4,null]")
            .replace(":8,", ":9,"),
    );
    let before = prior.data()?;
    let delete = approved::<DeleteTwinDocument>(Action::DestroyDocument(&before));
    let all = approved::<DeleteTwinDocuments>(Action::DestroyAll(twin()));
    beta(&delete).rejects(&DeleteTwinDocuments::request(TWIN)?, ContractError::Intent);
    let _ = beta(&delete).exchange(
        DeleteTwinDocument::request(TWIN, DOC)?,
        Method::Delete,
        &path,
        None,
        "",
    );
    let _ = beta(&all).exchange(
        DeleteTwinDocuments::request(TWIN)?,
        Method::Delete,
        &base,
        None,
        "",
    );
    Ok(())
}

#[test]
fn patch_result_must_advance_and_apply_null_removals() -> Result<()> {
    let patch = approved::<PatchTwinDocument>(Action::WriteDocument(twin(), name(), 7));
    let state = decode(br#"{"drop":null,"range":[1,null,3]}"#, 128)?;
    let delta = [("state", &state)];
    let req = PatchTwinDocument::request(TWIN, DOC, 7, &delta)?;
    let body = r#"{"version":7,"data":{"state":{"drop":null,"range":[1,null,3]}}}"#;
    let path = format!("{BASE}/twins/{TWIN}/documents/{DOC}");
    let applied = document().replace(",\"drop\":1", "");
    for bad in [
        document(),
        applied.replace(":8,", ":7,"),
        applied.replace("1,null", "1,0"),
        applied.replace("[1,null,3]", "[1,null]"),
        applied.replace("range", "other"),
    ] {
        failures::checked(beta(&patch), &req, Method::Patch, &path, body, &bad, None)?;
    }
    let put = approved::<PutTwinDocument>(Action::UnconditionalPut(twin(), name()));
    let response = format!(
        r#"{{"twin_id":"{TWIN}","document_name":"{DOC}","version":1,"data":{{"state":{{"drop":null,"range":[1,null,3]}}}}}}"#
    );
    let _ = beta(&put).exchange(
        PutTwinDocument::request(TWIN, DOC, &delta)?,
        Method::Put,
        &path,
        Some(r#"{"data":{"state":{"drop":null,"range":[1,null,3]}}}"#),
        &response,
    );
    Ok(())
}

#[test]
fn no_wrong_version_or_silent_clobber() -> Result<()> {
    let patch = approved::<PatchTwinDocument>(Action::WriteDocument(twin(), name(), 8));
    let state = decode(b"null", 8)?;
    let data = [("a", &state)];
    beta(&patch).rejects(
        &PatchTwinDocument::request(TWIN, DOC, 9, &data)?,
        ContractError::Scope,
    );
    beta(&patch).rejects(
        &PatchTwinDocument::request(TWIN, DOC, 8, &[])?,
        ContractError::Missing,
    );
    let no_version = approved::<PutTwinDocument>(Action::WriteDocument(twin(), name(), 8));
    beta(&no_version).rejects(
        &PutTwinDocument::request(TWIN, DOC, &data)?,
        ContractError::Missing,
    );
    let nested = decode(br#"[[[[[[[[[[[[[[[[[false]]]]]]]]]]]]]]]]]"#, 128)?;
    beta(&patch).rejects(
        &PatchTwinDocument::request(TWIN, DOC, 8, &[("a", &nested)])?,
        ContractError::Limit,
    );
    let get = approved::<GetTwinDocument>(Action::ReadDocument(twin(), name()));
    let path = format!("{BASE}/twins/{TWIN}/documents/{DOC}");
    beta(&get).rejects(
        &GetTwinDocument::request(TWIN, "other")?,
        ContractError::Scope,
    );
    beta(&get).rejects(
        &GetTwinDocument::request(TWIN, "../outer")?,
        ContractError::Value,
    );
    for invalid in [
        document().replace(TWIN, "other"),
        document().replace(DOC, "other"),
        document().replace(":8,", ":-1,"),
        document().replace("true", r#"true,"ok":true"#),
    ] {
        beta(&get).rejects_body(&GetTwinDocument::request(TWIN, DOC)?, &path, &invalid);
    }
    let list = approved::<ListTwinDocuments>(Action::ListDocuments(twin()));
    beta(&list).rejects_body(
        &ListTwinDocuments::request(TWIN)?,
        &format!("{BASE}/twins/{TWIN}"),
        r#"{"documents":[{"document_name":"dup"},{"document_name":"dup"}]}"#,
    );
    Ok(())
}
