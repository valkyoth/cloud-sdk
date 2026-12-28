use super::super::account::v3::project::*;
use super::super::annotations::v1::api::{CreateBinding, GetKey};
use super::super::search::v1alpha1::api::SearchResources;
use super::*;
use alloc::format;

impl Case<'_> {
    pub(super) fn rejects_body<O: Operation>(
        self,
        request: &Record<'_, O>,
        path: &str,
        response: &str,
    ) {
        let accepts = [RequestHeader::accept(MediaType::JSON)];
        let expected = ExpectedRequest::new(Method::Get, ok(RequestTarget::new(path)))
            .with_headers(ok(RequestHeaders::new(&accepts)));
        let fixture = ok(FixtureBody::new(response.as_bytes()));
        let received = ResponseFixture::success(fixture).with_content_type("application/json");
        let cases = [MockExchange::new(expected, received)];
        for mode in 0..3 {
            let client = self.client::<O>(&cases);
            let mut body = [0; 4096];
            let mut headers = [0; 2048];
            let result = match mode {
                0 => client.read_blocking(request, self.intent, WALL, &mut body, &mut headers),
                1 => send(client.read_async(request, self.intent, WALL, &mut body, &mut headers)),
                _ => ready(client.read_local_async(
                    request,
                    self.intent,
                    WALL,
                    &mut body,
                    &mut headers,
                )),
            };
            assert!(
                matches!(result, Err(CallError::Decode(_))),
                "{}: {result:?}",
                O::ID
            );
            assert!(client.transport.is_complete());
            assert!(body.iter().chain(&headers).all(|b| *b == 0));
        }
    }
}

#[test]
fn forged_project_identity_and_invalid_typed_replies_never_escape() -> Result<()> {
    let cx = Case {
        account: project(),
        intent: Intent::default().sensitive(),
        ..Case::default()
    };
    let request = GetProject::request(PROJECT)?;
    let path = format!("/account/v3/projects/{PROJECT}");
    for data in [
        format!(r#"{{"id":"{PROJECT}","organization_id":"{PROJECT}"}}"#),
        format!(r#"{{"id":"{ORG}","organization_id":"{ORG}"}}"#),
        format!(r#"{{"id":"{PROJECT}","organization_id":"{ORG}","status":false}}"#),
        format!(r#"{{"id":"{PROJECT}","organization_id":"{ORG}","created_at":"invalid"}}"#),
        format!(
            r#"{{"id":"{PROJECT}","organization_id":"{ORG}","srn":"srn://account.scw.eu/projects/{ORG}"}}"#
        ),
        format!(r#"{{"id":"{PROJECT}","organization_id":"{ORG}","id":"{PROJECT}"}}"#),
        format!(r#"{{"id":"{PROJECT}"}}"#),
        "[]".into(),
    ] {
        cx.rejects_body(&request, &path, &data);
    }
    Ok(())
}

#[test]
fn reject_page_count_mismatch_wrong_annotation_and_cursor_stall() -> Result<()> {
    let cx = Case {
        intent: Intent::default().sensitive(),
        ..Case::default()
    };
    let path = format!("/account/v3/projects?organization_id={ORG}&page_size=1");
    let list = ListProjects::request(ORG)?.with(ListProjects::PAGE_SIZE, 1)?;
    let item = format!(r#"{{"id":"{PROJECT}","organization_id":"{ORG}"}}"#);
    for data in [
        format!(r#"{{"projects":[{item}],"total_count":0}}"#),
        format!(r#"{{"projects":[{item},{item}],"total_count":2}}"#),
        format!(r#"{{"projects":[{item}]}}"#),
        r#"{"projects":[],"total_count":-1}"#.into(),
        r#"{"projects":[],"total_count":"92233720368547758080"}"#.into(),
    ] {
        cx.rejects_body(&list, &path, &data);
    }
    cx.rejects_body(
        &GetKey::request(PROJECT)?,
        &format!("/annotations/v1/keys/{PROJECT}"),
        &format!(r#"{{"id":"{ORG}"}}"#),
    );
    cx.rejects_body(
        &SearchResources::request("x", ORG)?.with(SearchResources::PAGE_TOKEN, "next")?,
        &format!("/search/v1alpha1/resources?query=x&organization_id={ORG}&page_token=next"),
        &format!(r#"{{"resources":[{item}],"next_page_token":"next"}}"#),
    );
    Ok(())
}

#[test]
fn explicit_null_and_assignment_limits_distinguish_absence_and_bad_inputs() -> Result<()> {
    let cx = Case {
        intent: Intent::default().sensitive(),
        ..Case::default()
    };
    assert!(
        CreateProject::request("abc", ORG)?
            .with_null(CreateProject::ORGANIZATION_ID)
            .is_err()
    );
    assert!(
        ListProjects::request(ORG)?
            .with_null(ListProjects::NAME)
            .is_err()
    );
    cx.rejects(
        &ListProjects::request(ORG)?.with(ListProjects::PROJECT_IDS, &[])?,
        ContractError::Value,
    );
    cx.rejects(
        &CreateBinding::request("https://example.org", PROJECT)?,
        ContractError::Value,
    );
    cx.rejects(
        &ListProjects::request(ORG)?.with(ListProjects::ORDER_BY, "other")?,
        ContractError::Value,
    );
    let list = ListProjects::request(ORG)?;
    assert!(
        list.with(ListProjects::PROJECT_IDS, &alloc::vec![PROJECT;8193])
            .is_err()
    );
    let mut budget = fields::Budget(4);
    let groups: &[&[u32]] = &[&[1], &[2, 3]];
    assert!(matches!(
        Array::<Array<u32>>::convert(&mut budget, groups),
        Err(ContractError::Limit)
    ));
    let mut budget = fields::Budget(10);
    assert!(matches!(
        Dictionary::<u32>::convert(&mut budget, &[("a", 1), ("b", 2), ("a", 3)]),
        Err(ContractError::Duplicate)
    ));
    Ok(())
}
