use super::*;
use crate::control::execute::ExecuteError;
use crate::progress::{PageLimits, ProgressError};
use cloud_sdk::pagination::{PaginationError, PaginationLimits};
use cloud_sdk_testkit::MockError;
use v1::{GetServerTypesAvailability, ListServersTypes, ListVolumesTypes};

const ACCEPT: &[RequestHeader<'_>] = &[RequestHeader::accept(MediaType::JSON)];
const SERVER: &str = r#"{"servers":{"DEV1-S":{"ncpus":2,"ram":2147483648}}}"#;
const VOLUME: &str = r#"{"volumes":{"l_ssd":{"constraints":{"min":1,"max":50000000000}}}}"#;
// Synthetic targets deliberately disagree with the original host, zone, size and position.
const LINK: (&str, &str) = (
    "LiNk",
    r#"<https://other.invalid/private?page=77>; rel="next", </different?page=99>; rel="last""#,
);
const LOCATION: (&str, &str) = ("LoCaTiOn", "/different");
const COUNT: (&str, &str) = ("x-ToTaL-CoUnT", "1");

fn catalog() -> Case<'static> {
    Case {
        account: AccountScope::Unscoped,
        locality: Locality::Zonal(Zone::FrPar1),
        intent: Intent::default(),
    }
}

fn exchange<'a>(
    path: &'a str,
    payload: &'a str,
    fields: &[(&str, &str)],
    storage: &'a mut [u8],
) -> MockExchange<'a> {
    let request = ExpectedRequest::new(Method::Get, ok(RequestTarget::new(path)))
        .with_headers(ok(RequestHeaders::new(ACCEPT)));
    let mut headers = ResponseHeaders::new(storage);
    for &(name, value) in fields {
        ok(headers.try_push(name, value.as_bytes(), HeaderSensitivity::Sensitive));
    }
    let reply = ResponseFixture::success(ok(FixtureBody::new(payload.as_bytes())))
        .with_content_type("application/json")
        .with_headers(headers);
    MockExchange::new(request, reply)
}

enum Expected {
    Page { header_total: Option<u64> },
    Decode(ContractError),
    InvalidTotal,
}

fn read<O: Operation>(
    request: &Record<'_, O>,
    path: &str,
    payload: &str,
    fields: &[(&str, &str)],
    expected: Expected,
) {
    let mut storage = [0; 512];
    let cases = [exchange(path, payload, fields, &mut storage)];
    let cx = catalog();
    for mode in 0..3 {
        let client = cx.client::<O>(&cases);
        let mut body = [0x55; 1024];
        let mut headers = [0x55; 1024];
        let result = match mode {
            0 => client.read_blocking(request, cx.intent, WALL, &mut body, &mut headers),
            1 => send(client.read_async(request, cx.intent, WALL, &mut body, &mut headers)),
            _ => ready(client.read_local_async(request, cx.intent, WALL, &mut body, &mut headers)),
        };
        assert!(client.transport.is_complete());
        assert!(body.iter().chain(&headers).all(|&b| b == 0));
        if let Err(error) = &result {
            assert_eq!(error.delivery_phase(), DeliveryPhase::ResponseStarted);
        }
        match expected {
            Expected::Page { header_total } => {
                let response = ok(result);
                assert_eq!(response.metadata().total_count, header_total);
                assert_eq!(response.page().and_then(Page::total), Some(1));
                assert_eq!(response.page().map(Page::count), Some(1));
                assert_eq!(format!("{response:?}"), "ControlResponse([redacted])");
            }
            Expected::Decode(reason) => {
                assert!(matches!(result, Err(CallError::Decode(actual)) if actual == reason));
            }
            Expected::InvalidTotal => assert!(matches!(
                result,
                Err(CallError::Execute(ExecuteError::Metadata {
                    status: StatusCode::OK,
                    error: ProgressError::InvalidHeader,
                }))
            )),
        }
    }
}

#[test]
fn both_v1_product_catalogs_ignore_link_and_retain_totals() -> Result<()> {
    read(
        &ListServersTypes::request()?.with(ListServersTypes::PER_PAGE, 3)?,
        &format!("{INSTANCE}/products/servers?per_page=3"),
        SERVER,
        &[LINK, COUNT],
        Expected::Page {
            header_total: Some(1),
        },
    );
    read(
        &ListVolumesTypes::request()?.with(ListVolumesTypes::PER_PAGE, 3)?,
        &format!("{INSTANCE}/products/volumes?per_page=3"),
        VOLUME,
        &[COUNT, LINK],
        Expected::Page {
            header_total: Some(1),
        },
    );
    Ok(())
}

#[test]
fn link_still_rejected_for_v1_availability_and_alpha_types() -> Result<()> {
    // Same service, version, path prefix, collection kind and count profile.
    let availability = GetServerTypesAvailability::request()?;
    let path = format!("{INSTANCE}/products/servers/availability");
    let payload = r#"{"servers":{"DEV1-S":{"availability":"available"}}}"#;
    read(
        &availability,
        &path,
        payload,
        &[COUNT],
        Expected::Page {
            header_total: Some(1),
        },
    );
    read(
        &availability,
        &path,
        payload,
        &[LINK, COUNT],
        Expected::Decode(ContractError::Value),
    );
    let alpha = alpha::ListServerTypes::request()?;
    let path = format!("{ALPHA}/server-types");
    let payload = r#"{"server_types":[{"name":"DEV1-S","vcpu_count":2,"memory":2147483648}],"total_count":1}"#;
    read(
        &alpha,
        &path,
        payload,
        &[],
        Expected::Page { header_total: None },
    );
    read(
        &alpha,
        &path,
        payload,
        &[LINK],
        Expected::Decode(ContractError::Value),
    );
    Ok(())
}

#[test]
fn location_is_forbidden_even_beside_an_ignored_link() -> Result<()> {
    for headers in [&[COUNT, LOCATION][..], &[LINK, COUNT, LOCATION]] {
        read(
            &ListServersTypes::request()?,
            &format!("{INSTANCE}/products/servers"),
            SERVER,
            headers,
            Expected::Decode(ContractError::Value),
        );
        read(
            &ListVolumesTypes::request()?,
            &format!("{INSTANCE}/products/volumes"),
            VOLUME,
            headers,
            Expected::Decode(ContractError::Value),
        );
    }
    Ok(())
}

#[test]
fn link_never_substitutes_for_counts_or_valid_entries() -> Result<()> {
    let volumes = ListVolumesTypes::request()?;
    let path = format!("{INSTANCE}/products/volumes");
    read(
        &volumes,
        &path,
        r#"{"volumes":{},"total_count":0}"#,
        &[LINK],
        Expected::Decode(ContractError::Missing),
    );
    for malformed in ["+2", "18446744073709551616"] {
        read(
            &volumes,
            &path,
            VOLUME,
            &[LINK, ("X-Total-Count", malformed)],
            Expected::InvalidTotal,
        );
    }
    read(
        &volumes,
        &path,
        VOLUME,
        &[LINK, ("X-Total-Count", "0")],
        Expected::Decode(ContractError::Value),
    );
    read(
        &volumes,
        &path,
        r#"{"volumes":{},"total_count":3}"#,
        &[LINK, COUNT],
        Expected::Decode(ContractError::Value),
    );
    read(
        &volumes,
        &path,
        r#"{"volumes":{"l_ssd":{"constraints":{"min":2,"max":1}}}}"#,
        &[LINK, COUNT],
        Expected::Decode(ContractError::Combination),
    );
    read(
        &ListServersTypes::request()?.with(ListServersTypes::PER_PAGE, 1)?,
        &format!("{INSTANCE}/products/servers?per_page=1"),
        r#"{"servers":{"a":{"ncpus":1,"ram":1},"b":{"ncpus":1,"ram":1}}}"#,
        &[LINK, ("X-Total-Count", "2")],
        Expected::Decode(ContractError::Limit),
    );
    Ok(())
}

fn step<O: Operation>(
    pager: &mut ReadPager<'_, MockTransport<'_>, O>,
    mode: u8,
) -> core::result::Result<Option<ControlResponse<O>>, PageError<MockError>> {
    let mut body = [0x55; 1024];
    let mut headers = [0x55; 1024];
    let result = match mode {
        0 => pager.next_blocking(WALL, &mut body, &mut headers),
        1 => send(pager.next_async(WALL, &mut body, &mut headers)),
        _ => ready(pager.next_local_async(WALL, &mut body, &mut headers)),
    };
    assert!(body.iter().chain(&headers).all(|&b| b == 0));
    result
}

fn walk<O: Operation>(
    selection: fn() -> Result<Record<'static, O>>,
    resource: &str,
    first: &str,
    second: &str,
) -> Result<()> {
    let cx = catalog();
    let path = |n| format!("{INSTANCE}/products/{resource}?per_page=1&page={n}");
    let (one, two) = (path(1), path(2));
    let limits = ok(PageLimits::new(ok(PaginationLimits::new(4, 8, 64)), 4096));
    let wrong = (
        "link",
        r#"</instance/v1/zones/nl-ams-2/products/servers?per_page=9&page=10>; rel="next""#,
    );
    for total in ["2", "3"] {
        let (mut a, mut b) = ([0; 512], [0; 512]);
        let cases = [
            exchange(&one, first, &[("X-Total-Count", "2"), LINK], &mut a),
            exchange(&two, second, &[wrong, ("X-Total-Count", total)], &mut b),
        ];
        for mode in 0..3 {
            let client = cx.client::<O>(&cases);
            let mut pager =
                ok(client.pages(selection()?, cx.intent, 1, limits, PageStorage::Numbered));
            let page = ok(step(&mut pager, mode)).ok_or(ContractError::Missing)?;
            assert_eq!(page.metadata().total_count, Some(2));
            assert_eq!(client.transport.remaining(), 1);
            let saved = pager.progress();
            assert_eq!(saved.items, 1);
            assert_eq!(saved.total, Some(2));
            assert!(!saved.complete);
            let next = step(&mut pager, mode);
            assert!(client.transport.is_complete());
            if total == "2" {
                assert!(ok(next).is_some());
                let progress = pager.progress();
                assert_eq!(progress.pages, 2);
                assert_eq!(progress.items, 2);
                assert_eq!(progress.total, Some(2));
                assert_eq!(
                    progress.body_bytes,
                    ok(u64::try_from(first.len().saturating_add(second.len())))
                );
                assert!(progress.complete);
                // Even a full last page with rel=next cannot cause a third GET.
                assert!(ok(step(&mut pager, mode)).is_none());
                assert_eq!(pager.progress(), progress);
            } else {
                assert!(matches!(
                    next,
                    Err(PageError::After(ProgressError::Pagination(
                        PaginationError::TraversalChanged
                    )))
                ));
                assert_eq!(pager.progress(), saved);
                assert!(matches!(
                    step(&mut pager, mode),
                    Err(PageError::Before(ProgressError::Cancelled))
                ));
            }
        }
    }
    Ok(())
}

#[test]
fn continuation_uses_local_page_numbers_and_stable_totals_only() -> Result<()> {
    walk(
        ListServersTypes::request,
        "servers",
        SERVER,
        r#"{"servers":{"DEV1-M":{"ncpus":3,"ram":4294967296}}}"#,
    )?;
    walk(
        ListVolumesTypes::request,
        "volumes",
        VOLUME,
        r#"{"volumes":{"b_ssd":{"constraints":{"min":1,"max":100000000000}}}}"#,
    )
}
