//! Public-API checks run without access to generated implementation internals.
#![cfg(feature = "control")]

use cloud_sdk::Method;
use cloud_sdk_scaleway::{
    control::{
        Operation, OperationInfo, Pagination, account::v3::project::ListProjects, find_operation,
        operations, vpc::v2::routes_with_nexthop::ListRoutesWithNexthop,
    },
    identity::{ApiVersion, Locality, Region, ReleaseTrack},
    workflow::Risk,
};

#[test]
fn catalogue_has_no_duplicates_skipped_chunks_or_fallbacks() {
    let mut previous = "";
    let mut count = 0usize;
    for entry in operations() {
        assert!(entry.id() > previous);
        assert_eq!(
            find_operation(entry.id()).map(OperationInfo::id),
            Some(entry.id())
        );
        assert_eq!(entry.track(), entry.version().track());
        assert_eq!(entry.id().split('/').nth(1), Some(entry.version().as_str()));
        previous = entry.id();
        count = count.saturating_add(1);
    }
    assert_eq!(count, 1591);
    assert_eq!(operations().filter(|e| e.experimental()).count(), 142);
    assert_eq!(operations().filter(|e| e.deprecated()).count(), 46);
    assert_eq!(
        operations()
            .filter(|e| e.deprecated() && e.experimental())
            .count(),
        1
    );
    assert_eq!(
        operations().next_back().map(OperationInfo::id),
        Some(previous)
    );
    for id in [
        "",
        "account/v3/ProjectApi",
        "Account/v3/ProjectApi/ListProjects",
        "account/v3/ProjectApi/ListProjects/",
        "account/v4/ProjectApi/ListProjects",
        "account/latest/ProjectApi/ListProjects",
        "s3/2006-03-01/ListBuckets",
        "generative_apis/v1/OpenaiApi/createResponse",
        "zzz",
    ] {
        assert!(find_operation(id).is_none());
    }
}

#[test]
fn discovery_distinguishes_service_binding_from_experimental_opt_in() {
    const LIST: OperationInfo = OperationInfo::of::<ListProjects>();
    assert_eq!(LIST.id(), ListProjects::ID);
    assert_eq!(LIST.version(), ApiVersion::V3);
    assert_eq!(LIST.service().as_str(), "account");
    assert_eq!(LIST.method(), Method::Get);
    assert_eq!(LIST.risk(), Risk::Read);
    assert!(!LIST.precondition());
    assert!(!LIST.sensitive_read());
    assert!(!LIST.experimental());
    assert!(!LIST.deprecated());
    type Legacy = cloud_sdk_scaleway::control::functions::v1beta1::api::CreateToken;
    let legacy = OperationInfo::of::<Legacy>();
    assert_eq!(legacy.deprecated(), Legacy::DEPRECATED);
    assert!(legacy.deprecated());
    assert!(!legacy.experimental());
    assert_eq!(LIST.pagination(), Some(Pagination::PageSize(100)));
    let export =
        OperationInfo::of::<cloud_sdk_scaleway::control::billing::v2beta1::api::ExportInvoices>();
    assert_eq!(export.pagination(), Some(Pagination::File(100)));
    assert!(LIST.localities().admits(Locality::Global));
    assert!(!LIST.localities().admits(Locality::Regional(Region::FrPar)));
    let route = OperationInfo::of::<ListRoutesWithNexthop>();
    assert_eq!(route.track(), ReleaseTrack::Stable);
    assert!(route.experimental());
    assert!(!route.localities().admits(Locality::Global));
    assert!(operations().any(|e| !e.experimental() && e.track() == ReleaseTrack::Alpha));
    assert!(operations().any(|e| e.precondition()));
    assert!(operations().any(|e| e.sensitive_read()));
}
