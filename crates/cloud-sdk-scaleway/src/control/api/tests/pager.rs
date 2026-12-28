use super::super::{
    account::v3::project::{GetProject, ListProjects},
    search::v1alpha1::api::SearchResources,
};
use super::*;
use crate::progress::{PageLimits, ProgressError};
use alloc::format;
use cloud_sdk::pagination::PaginationLimits;
use cloud_sdk::transport::{DeliveryClassified, DeliveryPhase};

mod transfers;

const ACCEPT: &[RequestHeader<'_>] = &[RequestHeader::accept(MediaType::JSON)];

fn page<'a>(path: &'a str, body: &'a str) -> MockExchange<'a> {
    let request = ExpectedRequest::new(Method::Get, ok(RequestTarget::new(path)))
        .with_headers(ok(RequestHeaders::new(ACCEPT)));
    let reply = ResponseFixture::success(ok(FixtureBody::new(body.as_bytes())))
        .with_content_type("application/json");
    MockExchange::new(request, reply)
}

fn cx() -> Case<'static> {
    Case {
        account: project(),
        intent: Intent::default().sensitive(),
        ..Case::default()
    }
}

fn limits() -> PageLimits {
    ok(PageLimits::new(ok(PaginationLimits::new(4, 8, 64)), 8192))
}

fn next<O: Operation>(
    pager: &mut ReadPager<'_, MockTransport<'_>, O>,
    mode: u8,
) -> Option<ControlResponse<O>> {
    let mut body = [0x88; 4096];
    let mut headers = [0x88; 1024];
    let answer = match mode {
        0 => ok(pager.next_blocking(WALL, &mut body, &mut headers)),
        1 => ok(send(pager.next_async(WALL, &mut body, &mut headers))),
        _ => ok(ready(pager.next_local_async(WALL, &mut body, &mut headers))),
    };
    assert!(body.iter().chain(&headers).all(|&b| b == 0));
    answer
}

#[test]
fn numbered_pages_retain_the_selection_and_finish_at_the_proven_count() -> Result<()> {
    let path = |n| {
        format!(
            "/account/v3/projects?organization_id={ORG}&page={n}&page_size=1&project_ids={PROJECT}"
        )
    };
    let first = path(1);
    let second = path(2);
    let payload = format!(
        r#"{{"projects":[{{"id":"{PROJECT}","organization_id":"{ORG}"}}],"total_count":2}}"#
    );
    let cases = [page(&first, &payload), page(&second, &payload)];
    for mode in 0..3 {
        let client = cx().client::<ListProjects>(&cases);
        let req = ListProjects::request(ORG)?.with(ListProjects::PROJECT_IDS, &[PROJECT])?;
        let mut pager = ok(client.pages(req, cx().intent, 1, limits(), PageStorage::Numbered));
        assert!(next(&mut pager, mode).is_some());
        assert_eq!(pager.progress().pages, 1);
        assert!(next(&mut pager, mode).is_some());
        assert_eq!(pager.progress().items, 2);
        assert!(pager.progress().complete);
        assert!(next(&mut pager, mode).is_none());
        assert!(client.transport.is_complete());
    }
    Ok(())
}

fn search() -> Result<Record<'static, SearchResources>> {
    SearchResources::request("x ?", ORG)?.with(SearchResources::PROJECT_IDS, &[PROJECT])
}
fn query(cursor: &str) -> alloc::string::String {
    format!(
        "/search/v1alpha1/resources?query=x%20%3F&organization_id={ORG}&project_ids={PROJECT}{cursor}&page_size=2"
    )
}
fn resource(cursor: &str) -> alloc::string::String {
    format!(
        r#"{{"resources":[{{"id":"{PROJECT}","project_id":"{PROJECT}","organization_id":"{ORG}"}}],"next_page_token":"{cursor}"}}"#
    )
}

#[test]
fn opaque_cursor_is_a_single_encoded_field_and_history_clears() -> Result<()> {
    let first = query("");
    let second = query("&page_token=a%2Bb%2F%3D%26");
    let payload = resource("a+b/=&");
    let cases = [page(&first, &payload), page(&second, r#"{"resources":[]}"#)];
    for mode in 0..3 {
        let client = cx().client::<SearchResources>(&cases);
        let mut current = [0x31; 64];
        let mut history = [0x31; 512];
        {
            let storage = PageStorage::Cursor {
                current: &mut current,
                history: &mut history,
            };
            let mut pager = ok(client.pages(search()?, cx().intent, 2, limits(), storage));
            assert!(next(&mut pager, mode).is_some());
            assert!(!pager.progress().complete);
            assert!(next(&mut pager, mode).is_some());
            assert!(next(&mut pager, mode).is_none());
            assert!(pager.progress().complete);
            assert_eq!(pager.progress().items, 1);
            assert_eq!(format!("{pager:?}"), "ReadPager([redacted])");
            assert!(client.transport.is_complete());
        }
        assert!(current.iter().chain(&history).all(|&b| b == 0));
    }
    Ok(())
}

#[test]
fn history_rejects_nonadjacent_cursor_replay_without_committing_the_bad_page() -> Result<()> {
    let first = query("");
    let second = query("&page_token=a");
    let third = query("&page_token=b");
    let a = resource("a");
    let b = resource("b");
    let exchanges = [page(&first, &a), page(&second, &b), page(&third, &a)];
    let client = cx().client::<SearchResources>(&exchanges);
    let mut current = [0; 64];
    let mut history = [0; 512];
    let storage = PageStorage::Cursor {
        current: &mut current,
        history: &mut history,
    };
    let mut pager = ok(client.pages(search()?, cx().intent, 2, limits(), storage));
    assert!(next(&mut pager, 0).is_some());
    assert!(next(&mut pager, 1).is_some());
    let saved = pager.progress();
    let mut body = [0; 4096];
    let mut headers = [0; 1024];
    let Err(error) = pager.next_blocking(WALL, &mut body, &mut headers) else {
        unreachable!("replayed cursor accepted")
    };
    assert!(matches!(
        error,
        PageError::After(ProgressError::Pagination(_))
    ));
    assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
    assert_eq!(pager.progress(), saved);
    assert!(matches!(
        pager.next_blocking(WALL, &mut body, &mut headers),
        Err(PageError::Before(ProgressError::Cancelled))
    ));
    assert!(client.transport.is_complete());
    Ok(())
}

#[test]
fn reject_mismatched_profiles_explicit_position_and_invalid_size_without_sending() -> Result<()> {
    let client = cx().client::<ListProjects>(&[]);
    let req = || ok(ListProjects::request(ORG));
    let pages = |req, size| client.pages(req, cx().intent, size, limits(), PageStorage::Numbered);
    assert!(pages(req().with(ListProjects::PAGE, 1)?, 1).is_err());
    assert!(pages(req().with(ListProjects::PAGE_SIZE, 1)?, 1).is_err());
    assert!(pages(req(), 0).is_err());
    assert!(pages(req(), u32::MAX).is_err());
    assert!(
        client
            .pages(
                GetProject::request(PROJECT)?,
                cx().intent,
                1,
                limits(),
                PageStorage::Numbered
            )
            .is_err()
    );
    let mut current = [99; 64];
    let mut history = [99; 512];
    let storage = PageStorage::Cursor {
        current: &mut current,
        history: &mut history,
    };
    assert!(
        client
            .pages(req(), cx().intent, 1, limits(), storage)
            .is_err()
    );
    assert!(current.iter().chain(&history).all(|&b| b == 0));
    assert!(client.transport.is_complete());
    Ok(())
}

#[test]
fn explicit_null_token_is_not_terminal_on_a_nonnullable_operation() -> Result<()> {
    let first = query("");
    let rows = [page(&first, r#"{"resources":[],"next_page_token":null}"#)];
    let client = cx().client::<SearchResources>(&rows);
    let mut current = [0; 64];
    let mut history = [0; 512];
    let storage = PageStorage::Cursor {
        current: &mut current,
        history: &mut history,
    };
    let mut pager = ok(client.pages(search()?, cx().intent, 2, limits(), storage));
    let failure = pager.next_blocking(WALL, &mut [0; 4096], &mut [0; 1024]);
    assert!(matches!(
        failure,
        Err(PageError::Call(CallError::Decode(_)))
    ));
    assert_eq!(pager.progress().pages, 0);
    assert!(!pager.progress().complete);
    assert!(client.transport.is_complete());
    Ok(())
}

#[test]
fn instance_uses_per_page_and_header_count_with_csv_filters() -> Result<()> {
    use super::super::instance::v1::api::ListServers;
    use crate::identity::Zone;
    use cloud_sdk::transport::{HeaderSensitivity, ResponseHeaders};
    let case = Case {
        locality: Locality::Zonal(Zone::FrPar1),
        ..cx()
    };
    let path = format!(
        "/instance/v1/zones/fr-par-1/servers?per_page=3&page=1&project={PROJECT}&tags=one%2Ctwo"
    );
    let expected = ExpectedRequest::new(Method::Get, ok(RequestTarget::new(&path)))
        .with_headers(ok(RequestHeaders::new(ACCEPT)));
    let mut storage = [0; 128];
    let mut retained = ResponseHeaders::new(&mut storage);
    ok(retained.try_push("X-Total-Count", b"0", HeaderSensitivity::Sensitive));
    let reply = ResponseFixture::success(ok(FixtureBody::new(br#"{"servers":[]}"#)))
        .with_content_type("application/json")
        .with_headers(retained);
    let exchanges = [MockExchange::new(expected, reply)];
    let client = case.client::<ListServers>(&exchanges);
    let request = ListServers::request()?
        .with(ListServers::PROJECT, PROJECT)?
        .with(ListServers::TAGS, &["one", "two"])?;
    let mut pager = ok(client.pages(request, case.intent, 3, limits(), PageStorage::Numbered));
    assert!(next(&mut pager, 0).is_some());
    assert_eq!(pager.progress().total, Some(0));
    assert!(pager.progress().complete);
    assert!(client.transport.is_complete());
    Ok(())
}

#[test]
fn stable_total_and_aggregate_byte_cap_are_both_enforced() -> Result<()> {
    let path = |n| {
        format!(
            "/account/v3/projects?organization_id={ORG}&page={n}&page_size=1&project_ids={PROJECT}"
        )
    };
    let first = path(1);
    let second = path(2);
    let payload = |total| {
        format!(
            r#"{{"projects":[{{"id":"{PROJECT}","organization_id":"{ORG}"}}],"total_count":{total}}}"#
        )
    };
    let origin = payload(2);
    let changed = payload(3);
    for (another, budget) in [
        (&changed, 8192u64),
        (&origin, ok(u64::try_from(origin.len())).saturating_add(1)),
    ] {
        let exchanges = [page(&first, &origin), page(&second, another)];
        let client = cx().client::<ListProjects>(&exchanges);
        let limits = ok(PageLimits::new(
            ok(PaginationLimits::new(3, 10, 64)),
            budget,
        ));
        let req = ListProjects::request(ORG)?.with(ListProjects::PROJECT_IDS, &[PROJECT])?;
        let mut pager = ok(client.pages(req, cx().intent, 1, limits, PageStorage::Numbered));
        assert!(next(&mut pager, 1).is_some());
        let progress = pager.progress();
        let reply = pager.next_blocking(WALL, &mut [0; 4096], &mut [0; 1024]);
        assert!(reply.is_err());
        assert_eq!(pager.progress(), progress);
        assert!(matches!(
            pager.next_blocking(WALL, &mut [0; 4096], &mut [0; 1024]),
            Err(PageError::Before(ProgressError::Cancelled))
        ));
    }
    Ok(())
}

#[test]
fn dropping_an_in_flight_page_cancels_the_traversal_and_clears_the_scratch() -> Result<()> {
    use cloud_sdk::authentication::{AsyncAuthenticatedTransport, AuthenticatedRequest};
    use cloud_sdk::transport::{
        AsyncResponseStaging, BoundTransport, EndpointIdentity, EndpointIdentityError,
        ResponseCompletion, TransportFailure,
    };
    type StdResult<T, E> = core::result::Result<T, E>;
    struct Stalled(EndpointIdentity<'static>);
    impl BoundTransport for Stalled {
        fn endpoint_identity(&self) -> StdResult<EndpointIdentity<'_>, EndpointIdentityError> {
            Ok(self.0)
        }
    }
    impl AsyncAuthenticatedTransport for Stalled {
        type Error = TransportFailure<()>;
        async fn send_authenticated<'t, 'r, 'p, 'w, 'b>(
            &'t self,
            _request: AuthenticatedRequest<'r, 'p>,
            mut response: AsyncResponseStaging<'w, 'b>,
        ) -> StdResult<ResponseCompletion, Self::Error>
        where
            't: 'w,
            'r: 'w,
            'p: 'w,
            'b: 'w,
        {
            ok(response.body_mut()).fill(0x55);
            core::future::pending().await
        }
    }
    let route = ok(SearchResources::route(Locality::Global));
    let endpoint = ok(Destination::control(route, cx().account)).identity();
    let client = ok(ControlClient::with_trusted_transport(
        route,
        cx().account,
        Stalled(endpoint),
    ));
    let mut current = [1; 64];
    let mut history = [1; 512];
    let mut body = [1; 4096];
    let mut headers = [1; 1024];
    {
        let storage = PageStorage::Cursor {
            current: &mut current,
            history: &mut history,
        };
        let mut pager = ok(client.pages(search()?, cx().intent, 2, limits(), storage));
        {
            let call = pager.next_async(WALL, &mut body, &mut headers);
            assert!(
                core::pin::pin!(call)
                    .poll(&mut Context::from_waker(Waker::noop()))
                    .is_pending()
            );
        }
        assert!(body.iter().chain(&headers).all(|&b| b == 0));
        assert_eq!(pager.progress().pages, 0);
        let again = send(pager.next_async(WALL, &mut body, &mut headers));
        assert!(matches!(
            again,
            Err(PageError::Before(ProgressError::Cancelled))
        ));
    }
    assert!(current.iter().chain(&history).all(|&b| b == 0));
    Ok(())
}
