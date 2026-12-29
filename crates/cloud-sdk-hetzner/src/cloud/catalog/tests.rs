use cloud_sdk::operation::{PreparationStorage, PrepareOperation};

use super::{
    CatalogGetEndpoint, CatalogId, CatalogListEndpoint, CatalogListRequest, CatalogRequestError,
    CatalogSingletonEndpoint, PublicImageKind, validate_written_path,
};
use crate::EndpointGroup;
use crate::pagination::{Page, PerPage, Sort, SortDirection, SortKey};
use crate::prepared::{HetznerPreparationError, HetznerPreparedOperation};
use crate::request::{ApiBaseUrl, EndpointPathError};

#[test]
fn catalog_list_paths_match_api_matrix() {
    assert_eq!(
        CatalogListEndpoint::Locations
            .path()
            .map(|path| path.as_str()),
        Ok("/locations")
    );
    assert_eq!(
        CatalogListEndpoint::ServerTypes
            .path()
            .map(|path| path.as_str()),
        Ok("/server_types")
    );
    assert_eq!(
        CatalogListEndpoint::LoadBalancerTypes
            .path()
            .map(|path| path.as_str()),
        Ok("/load_balancer_types")
    );
    assert_eq!(
        CatalogListEndpoint::Isos.path().map(|path| path.as_str()),
        Ok("/isos")
    );
    assert_eq!(
        CatalogListEndpoint::PublicImages(PublicImageKind::System)
            .path()
            .map(|path| path.as_str()),
        Ok("/images")
    );
}

#[test]
fn catalog_get_paths_match_api_matrix() {
    let id = CatalogId::new(42);
    let mut output = [0u8; 64];
    let Some(id) = id else {
        unreachable!("security fixture construction failed");
    };
    let request = CatalogGetEndpoint::LoadBalancerType(id);
    assert_eq!(request.write_path(&mut output), Ok(23));
    let path = output
        .get(..23)
        .and_then(|bytes| core::str::from_utf8(bytes).ok());
    assert_eq!(path, Some("/load_balancer_types/42"));
}

#[test]
fn catalog_get_path_reports_too_small_buffer() {
    let id = CatalogId::new(42);
    let mut output = [0u8; 4];
    let Some(id) = id else {
        unreachable!("security fixture construction failed");
    };
    let request = CatalogGetEndpoint::Location(id);
    assert_eq!(
        request.write_path(&mut output),
        Err(CatalogRequestError::PathBufferTooSmall)
    );
}

#[test]
fn catalog_written_path_validation_rejects_invalid_paths() {
    assert_eq!(validate_written_path(b"/images/42", 10), Ok(()));
    assert_eq!(
        validate_written_path(b"/images/../42", 13),
        Err(CatalogRequestError::InvalidPath(
            EndpointPathError::ParentDirectorySegment
        ))
    );
    assert_eq!(
        validate_written_path(b"/images/\xff", 9),
        Err(CatalogRequestError::PathEncodingFailed)
    );
}

#[test]
fn catalog_pricing_path_matches_api_matrix() {
    assert_eq!(
        CatalogSingletonEndpoint::Pricing
            .path()
            .map(|path| path.as_str()),
        Ok("/pricing")
    );
    assert_eq!(
        CatalogSingletonEndpoint::Pricing.endpoint_group(),
        EndpointGroup::Pricing
    );
}

#[test]
fn catalog_list_query_writes_pagination_and_sorting() {
    let page = Page::new(2);
    let per_page = PerPage::new(50);
    let sort_key = SortKey::new("name");
    let mut output = [0u8; 64];
    let (Ok(page), Ok(per_page), Ok(sort_key)) = (page, per_page, sort_key) else {
        unreachable!("security fixture construction failed");
    };
    let request = CatalogListRequest::new(CatalogListEndpoint::Locations)
        .with_page(page)
        .and_then(|request| request.with_per_page(per_page))
        .and_then(|request| request.with_sort(Sort::new(sort_key, SortDirection::Asc)));
    let Ok(request) = request else {
        unreachable!("security fixture construction failed");
    };
    assert_eq!(request.write_query(&mut output), Ok(34));
    let query = output
        .get(..34)
        .and_then(|bytes| core::str::from_utf8(bytes).ok());
    assert_eq!(query, Some("page=2&per_page=50&sort=name%3Aasc"));
}

#[test]
fn catalog_all_list_endpoints_accept_pagination_from_api_matrix() {
    let endpoints = [
        CatalogListEndpoint::Locations,
        CatalogListEndpoint::ServerTypes,
        CatalogListEndpoint::LoadBalancerTypes,
        CatalogListEndpoint::Isos,
        CatalogListEndpoint::PublicImages(PublicImageKind::System),
    ];
    let page = Page::new(1);
    let Ok(page) = page else {
        unreachable!("security fixture construction failed");
    };
    for endpoint in endpoints {
        assert!(CatalogListRequest::new(endpoint).with_page(page).is_ok());
    }
}

#[test]
fn catalog_sortable_list_endpoints_write_sort_query_from_api_matrix() {
    let endpoints = [
        CatalogListEndpoint::Locations,
        CatalogListEndpoint::ServerTypes,
        CatalogListEndpoint::Isos,
        CatalogListEndpoint::PublicImages(PublicImageKind::System),
    ];
    let sort_key = SortKey::new("name");
    let Ok(sort_key) = sort_key else {
        unreachable!("security fixture construction failed");
    };
    for endpoint in endpoints {
        let mut output = [0u8; 64];
        let request =
            CatalogListRequest::new(endpoint).with_sort(Sort::new(sort_key, SortDirection::Desc));
        let Ok(request) = request else {
            unreachable!("security fixture construction failed");
        };
        assert_eq!(
            request.write_query(&mut output),
            Ok(sort_query_len(endpoint))
        );
    }
}

#[test]
fn catalog_public_image_query_is_restricted_to_public_types() {
    let mut output = [0u8; 64];
    let request = CatalogListRequest::new(CatalogListEndpoint::PublicImages(PublicImageKind::App));
    assert_eq!(request.write_query(&mut output), Ok(8));
    let query = output
        .get(..8)
        .and_then(|bytes| core::str::from_utf8(bytes).ok());
    assert_eq!(query, Some("type=app"));
}

#[test]
fn catalog_public_image_endpoint_preserves_kind_during_preparation() {
    use crate::association::{AssociatedOperation, operations::ListImages};

    for (kind, expected) in [
        (PublicImageKind::System, "/images?type=system"),
        (PublicImageKind::App, "/images?type=app"),
    ] {
        let endpoint = CatalogListEndpoint::PublicImages(kind);
        let operation = AssociatedOperation::<ListImages, _>::endpoint(endpoint)
            .unwrap_or_else(|_| unreachable!());
        let mut target = [0; 32];
        let prepared = endpoint
            .prepare(PreparationStorage::new(&mut target, &mut []))
            .unwrap_or_else(|_| unreachable!());
        assert_eq!(prepared.transport_request().target().as_str(), expected);
        let prepared = operation
            .prepare_typed(PreparationStorage::new(&mut target, &mut []))
            .unwrap_or_else(|_| unreachable!());
        assert_eq!(
            prepared.as_untyped().transport_request().target().as_str(),
            expected
        );
    }
}

#[test]
fn public_image_queries_keep_one_matching_type() {
    use crate::cloud::images::{ImageListRequest, ImageTypeFilter};

    let endpoint = CatalogListEndpoint::PublicImages(PublicImageKind::System);
    let page = Page::new(2).unwrap_or_else(|_| unreachable!());
    let mut target = [0; 32];
    let query = ImageListRequest::new().with_page(page);
    for request in [query, query.with_type(ImageTypeFilter::System)] {
        let prepared = HetznerPreparedOperation::query(endpoint, request)
            .prepare(PreparationStorage::new(&mut target, &mut []))
            .unwrap_or_else(|_| unreachable!());
        assert_eq!(
            prepared.transport_request().target().as_str(),
            "/images?page=2&type=system"
        );
    }
    let conflicting = query.with_type(ImageTypeFilter::Snapshot);
    assert!(matches!(
        HetznerPreparedOperation::query(endpoint, conflicting)
            .prepare(PreparationStorage::new(&mut target, &mut [])),
        Err(HetznerPreparationError::OperationMismatch)
    ));
    assert_eq!(target, [0; 32]);
}

#[test]
fn sorted_catalog_pages_prepare_the_expected_get_targets() {
    for (endpoint, key, direction, expected) in [
        (
            CatalogListEndpoint::Isos,
            "name",
            SortDirection::Asc,
            "/isos?page=2&sort=name%3Aasc",
        ),
        (
            CatalogListEndpoint::ServerTypes,
            "id",
            SortDirection::Desc,
            "/server_types?page=2&sort=id%3Adesc",
        ),
        (
            CatalogListEndpoint::LoadBalancerTypes,
            "max_assigned_certificates",
            SortDirection::Asc,
            "/load_balancer_types?page=2&sort=max_assigned_certificates%3Aasc",
        ),
    ] {
        let page = Page::new(2).unwrap_or_else(|_| unreachable!());
        let key = SortKey::new(key).unwrap_or_else(|_| unreachable!());
        let request = CatalogListRequest::new(endpoint)
            .with_page(page)
            .and_then(|r| r.with_sort(Sort::new(key, direction)))
            .unwrap_or_else(|_| unreachable!("valid sorted catalog page"));
        let mut target = [0; 64];
        let prepared = request
            .prepare(PreparationStorage::new(&mut target, &mut []))
            .unwrap_or_else(|_| unreachable!("catalog preparation failed"));
        assert_eq!(
            prepared.transport_request().method(),
            cloud_sdk::Method::Get
        );
        assert_eq!(prepared.transport_request().target().as_str(), expected);
    }
}

#[test]
fn catalog_sort_fields_follow_each_list_contract() {
    let key = SortKey::new("created").unwrap_or_else(|_| unreachable!("valid key syntax"));
    for endpoint in [
        CatalogListEndpoint::Isos,
        CatalogListEndpoint::ServerTypes,
        CatalogListEndpoint::Locations,
    ] {
        assert_eq!(
            CatalogListRequest::new(endpoint).with_sort(Sort::new(key, SortDirection::Asc)),
            Err(CatalogRequestError::UnsupportedSorting)
        );
    }
    let images = CatalogListRequest::new(CatalogListEndpoint::PublicImages(PublicImageKind::App));
    assert!(images.with_sort(Sort::new(key, SortDirection::Asc)).is_ok());
    let status = SortKey::new("status").unwrap_or_else(|_| unreachable!());
    assert_eq!(
        images.with_sort(Sort::new(status, SortDirection::Desc)),
        Err(CatalogRequestError::UnsupportedSorting)
    );
}

#[test]
fn load_balancer_types_reject_unlisted_sort_fields() {
    let sort_key = SortKey::new("created");
    let Ok(sort_key) = sort_key else {
        unreachable!("security fixture construction failed");
    };
    let request = CatalogListRequest::new(CatalogListEndpoint::LoadBalancerTypes)
        .with_sort(Sort::new(sort_key, SortDirection::Asc));
    assert_eq!(request, Err(CatalogRequestError::UnsupportedSorting));
}

#[test]
fn catalog_list_requests_are_cloud_get_requests() {
    let request = CatalogListRequest::new(CatalogListEndpoint::ServerTypes);
    assert_eq!(request.method().as_str(), "GET");
    assert_eq!(request.api_base_url(), ApiBaseUrl::CloudV1);
    assert_eq!(
        request.endpoint().endpoint_group(),
        EndpointGroup::ServerTypes
    );
}

fn sort_query_len(endpoint: CatalogListEndpoint) -> usize {
    match endpoint {
        CatalogListEndpoint::Locations
        | CatalogListEndpoint::Isos
        | CatalogListEndpoint::ServerTypes => 16,
        CatalogListEndpoint::PublicImages(_) => 28,
        CatalogListEndpoint::LoadBalancerTypes => 16,
    }
}
