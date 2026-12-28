use super::{
    FloatingIpActionEndpoint, FloatingIpAddress, FloatingIpAssignRequest,
    FloatingIpChangeDnsPtrRequest, FloatingIpCreatePlacement, FloatingIpCreateRequest,
    FloatingIpDnsPtr, FloatingIpDnsPtrIntent, FloatingIpEndpoint, FloatingIpHomeLocation,
    FloatingIpId, FloatingIpListRequest, FloatingIpName, FloatingIpProtectionRequest,
    FloatingIpSortField, FloatingIpType,
};
use crate::EndpointGroup;
use crate::actions::ActionId;
use crate::labels::LabelSelector;
use crate::pagination::{Page, PerPage, SortDirection};

#[test]
fn storage_ip_floating_ip_paths_match_api_matrix() {
    let id = FloatingIpId::new(42);
    assert!(id.is_some(), "fixture floating IP ID must validate");
    let Some(id) = id else {
        unreachable!("security fixture construction failed")
    };
    let action_id = ActionId::new(9);
    assert!(action_id.is_some(), "fixture action ID must validate");
    let Some(action_id) = action_id else {
        unreachable!("security fixture construction failed")
    };
    let mut output = [0u8; 88];
    assert_eq!(FloatingIpEndpoint::List.write_path(&mut output), Ok(13));
    assert_eq!(FloatingIpEndpoint::Get(id).write_path(&mut output), Ok(16));
    assert_eq!(FloatingIpEndpoint::Update(id).method().as_str(), "PUT");
    assert_eq!(FloatingIpEndpoint::Delete(id).method().as_str(), "DELETE");
    assert_eq!(
        FloatingIpEndpoint::Create.endpoint_group(),
        EndpointGroup::FloatingIps
    );

    assert_eq!(
        FloatingIpActionEndpoint::ListAll.write_path(&mut output),
        Ok(21)
    );
    assert_eq!(
        FloatingIpActionEndpoint::Get(action_id).write_path(&mut output),
        Ok(23)
    );
    assert_eq!(
        FloatingIpActionEndpoint::ListForFloatingIp(id).write_path(&mut output),
        Ok(24)
    );
    assert_eq!(
        FloatingIpActionEndpoint::Assign(id).write_path(&mut output),
        Ok(31)
    );
    assert_eq!(
        FloatingIpActionEndpoint::ChangeDnsPtr(id).write_path(&mut output),
        Ok(39)
    );
    assert_eq!(
        FloatingIpActionEndpoint::ChangeProtection(id).write_path(&mut output),
        Ok(42)
    );
    let path = output
        .get(..42)
        .and_then(|bytes| core::str::from_utf8(bytes).ok());
    assert_eq!(path, Some("/floating_ips/42/actions/change_protection"));
    assert_eq!(
        FloatingIpActionEndpoint::Unassign(id).write_path(&mut output),
        Ok(33)
    );
}

#[test]
fn floating_ip_filter_is_one_encoded_parameter() {
    for (address, expected) in [
        ("192.0.2.1", "ip=192.0.2.1"),
        ("2001:db8::1", "ip=2001%3Adb8%3A%3A1"),
    ] {
        let ip = FloatingIpAddress::new(address).unwrap_or_else(|_| unreachable!());
        let request = super::FloatingIpListRequest::new().with_ip(ip);
        let mut output = [0; 64];
        let len = request
            .write_query(&mut output)
            .unwrap_or_else(|_| unreachable!());
        assert_eq!(output.get(..len), Some(expected.as_bytes()));
        assert!(request.write_query(&mut [0; 3]).is_err());
    }
}

#[test]
fn storage_ip_floating_ip_query_writes_filters_pagination_and_sorting() {
    let selector = LabelSelector::new("env=prod");
    assert!(selector.is_ok(), "fixture label selector must validate");
    let Ok(selector) = selector else {
        unreachable!("security fixture construction failed")
    };
    let name = FloatingIpName::new("edge-ip");
    assert!(name.is_ok(), "fixture floating IP name must validate");
    let Ok(name) = name else {
        unreachable!("security fixture construction failed")
    };
    let page = Page::new(2);
    assert!(page.is_ok(), "fixture page must validate");
    let Ok(page) = page else {
        unreachable!("security fixture construction failed")
    };
    let per_page = PerPage::new(25);
    assert!(per_page.is_ok(), "fixture per_page must validate");
    let Ok(per_page) = per_page else {
        unreachable!("security fixture construction failed")
    };
    let mut output = [0u8; 112];
    let request = FloatingIpListRequest::new()
        .with_label_selector(selector)
        .with_name(name)
        .with_page(page)
        .with_per_page(per_page)
        .with_sort(FloatingIpSortField::Created, SortDirection::Desc);
    let written = request.write_query(&mut output);
    assert_eq!(written, Ok(77));
    let query = output
        .get(..77)
        .and_then(|bytes| core::str::from_utf8(bytes).ok());
    assert_eq!(
        query,
        Some("label_selector=env%3Dprod&name=edge-ip&page=2&per_page=25&sort=created%3Adesc")
    );
}

#[test]
fn storage_ip_floating_ip_create_selection_is_explicit() {
    let location = FloatingIpHomeLocation::new("fsn1");
    assert!(
        location.is_ok(),
        "fixture floating IP home location must validate"
    );
    let Ok(location) = location else {
        unreachable!("security fixture construction failed")
    };
    let request = FloatingIpCreateRequest::new(
        FloatingIpType::Ipv6,
        FloatingIpCreatePlacement::HomeLocation(location),
    );
    assert_eq!(
        request.placement(),
        FloatingIpCreatePlacement::HomeLocation(location)
    );
}

#[test]
fn storage_ip_floating_ip_action_markers_preserve_required_fields() {
    let server = FloatingIpId::new(42);
    assert!(server.is_some(), "fixture server ID must validate");
    let Some(server) = server else {
        unreachable!("security fixture construction failed")
    };
    let assign = FloatingIpAssignRequest::new(server);
    assert_eq!(assign.server(), server);

    let ip = FloatingIpAddress::new("2001:db8::1");
    assert!(ip.is_ok(), "fixture floating IP address must validate");
    let Ok(ip) = ip else {
        unreachable!("security fixture construction failed")
    };
    let ptr = FloatingIpDnsPtr::new("server.example.com");
    assert!(ptr.is_ok(), "fixture floating IP DNS PTR must validate");
    let Ok(ptr) = ptr else {
        unreachable!("security fixture construction failed")
    };
    let set = FloatingIpChangeDnsPtrRequest::new(ip, FloatingIpDnsPtrIntent::Set(ptr));
    assert_eq!(set.dns_ptr(), FloatingIpDnsPtrIntent::Set(ptr));
    let reset = FloatingIpChangeDnsPtrRequest::new(ip, FloatingIpDnsPtrIntent::Reset);
    assert_eq!(reset.dns_ptr(), FloatingIpDnsPtrIntent::Reset);
    assert!(FloatingIpProtectionRequest::new(true).delete());
}
