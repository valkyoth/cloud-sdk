use super::actions::{
    DnsPtrIntent, ServerActionEndpoint, ServerActionKind, ServerActionRequest, ServerImageType,
};
use super::{
    PrimaryIpSelection, ServerCreateRequest, ServerEndpoint, ServerId, ServerListRequest,
    ServerMetricType, ServerMetricTypes, ServerMetricsRequest, ServerMetricsStep,
    ServerMetricsStepError, ServerName, ServerPublicNet, ServerReference, ServerRequestError,
    ServerResourceId, ServerSortField, ServerStatus, TextValue, TimestampValue, UserData,
};
use crate::EndpointGroup;
use crate::actions::ActionId;
use crate::labels::LabelSelector;
use crate::pagination::{Page, PerPage, SortDirection};
use crate::request::ApiBaseUrl;
use core::fmt::Write;

#[test]
fn server_paths_match_api_matrix() {
    let id = ServerId::new(42);
    let mut output = [0u8; 64];
    let Some(id) = id else {
        unreachable!("security fixture construction failed");
    };
    assert_eq!(ServerEndpoint::List.write_path(&mut output), Ok(8));
    assert_eq!(ServerEndpoint::Get(id).write_path(&mut output), Ok(11));
    assert_eq!(ServerEndpoint::Metrics(id).write_path(&mut output), Ok(19));
    let path = output
        .get(..19)
        .and_then(|bytes| core::str::from_utf8(bytes).ok());
    assert_eq!(path, Some("/servers/42/metrics"));
    assert_eq!(ServerEndpoint::Delete(id).method().as_str(), "DELETE");
    assert_eq!(ServerEndpoint::Create.api_base_url(), ApiBaseUrl::CloudV1);
    assert_eq!(
        ServerEndpoint::Create.endpoint_group(),
        EndpointGroup::Servers
    );
}

#[test]
fn server_list_query_writes_filters_pagination_and_sorting() {
    let name = ServerName::new("web-1");
    let selector = LabelSelector::new("env=prod");
    let page = Page::new(2);
    let per_page = PerPage::new(25);
    let mut output = [0u8; 160];
    let (Ok(name), Ok(selector), Ok(page), Ok(per_page)) = (name, selector, page, per_page) else {
        unreachable!("security fixture construction failed");
    };
    let request = ServerListRequest::new()
        .with_name(name)
        .with_label_selector(selector)
        .with_status(ServerStatus::Running)
        .with_page(page)
        .with_per_page(per_page)
        .with_sort(ServerSortField::Created, SortDirection::Desc);
    let written = request.write_query(&mut output);
    assert_eq!(written, Ok(90));
    let query = output
        .get(..90)
        .and_then(|bytes| core::str::from_utf8(bytes).ok());
    assert_eq!(
        query,
        Some(
            "label_selector=env%3Dprod&name=web-1&page=2&per_page=25&sort=created%3Adesc&status=running"
        )
    );
}

#[test]
fn server_create_validates_required_fields_and_mutual_exclusions() {
    let name = ServerName::new("web-1");
    let server_type = ServerReference::new("cpx22");
    let image = ServerReference::new("ubuntu-24.04");
    let (Ok(name), Ok(server_type), Ok(image)) = (name, server_type, image) else {
        unreachable!("security fixture construction failed");
    };
    let request = ServerCreateRequest::new(name, server_type, image);
    let user_data = UserData::new("#cloud-config\n");
    let Ok(user_data) = user_data else {
        unreachable!("security fixture construction failed");
    };
    let request = request.with_user_data(user_data);
    assert_eq!(request.endpoint(), ServerEndpoint::Create);
    let mut debug = DebugBuffer::new();
    assert!(write!(&mut debug, "{request:?}").is_ok());
    let debug = debug.as_str();
    assert!(debug.contains("[redacted]"));
    assert!(!debug.contains("#cloud-config"));

    let primary_ip = ServerResourceId::new(7);
    let Some(primary_ip) = primary_ip else {
        unreachable!("security fixture construction failed");
    };
    assert_eq!(
        ServerPublicNet::new(
            false,
            true,
            PrimaryIpSelection::Id(primary_ip),
            PrimaryIpSelection::Auto,
        ),
        Err(ServerRequestError::MutuallyExclusiveFields)
    );
}

#[test]
fn server_user_data_writes_json_string_without_raw_interpolation() {
    let user_data = UserData::new("#cloud-config\nwrite_files:\n- path: \"C:\\\\tmp\"\n");
    let mut output = [0u8; 96];
    let Ok(user_data) = user_data else {
        unreachable!("security fixture construction failed");
    };
    let written = user_data.write_json_string(&mut output);
    assert_eq!(written, Ok(54));
    let body_value = output
        .get(..54)
        .and_then(|bytes| core::str::from_utf8(bytes).ok());
    assert_eq!(
        body_value,
        Some("\"#cloud-config\\nwrite_files:\\n- path: \\\"C:\\\\\\\\tmp\\\"\\n\"")
    );

    let user_data = UserData::new("quoted \" value");
    let mut output = [0xa5_u8; 8];
    let Ok(user_data) = user_data else {
        unreachable!("security fixture construction failed");
    };
    let original = output;
    assert_eq!(
        user_data.write_json_string(&mut output),
        Err(ServerRequestError::BodyBufferTooSmall)
    );
    assert_eq!(output, original);
}

#[test]
fn server_text_values_reject_json_and_bidi_spoofing_bytes() {
    assert_eq!(
        ServerReference::new("cpx22\\bad"),
        Err(ServerRequestError::InvalidReference)
    );
    assert_eq!(
        ServerReference::new("cpx22\"bad"),
        Err(ServerRequestError::InvalidReference)
    );
    assert_eq!(
        TextValue::new("server.example.com\u{202E}"),
        Err(ServerRequestError::InvalidText)
    );
    assert_eq!(
        TextValue::new("image \"description\""),
        Err(ServerRequestError::InvalidText)
    );
}

#[test]
fn server_timestamp_validation_enforces_utc_calendar_bounds() {
    assert_eq!(
        TimestampValue::new("9999-99-99T99:99:99Z").map(TimestampValue::as_str),
        Err(ServerRequestError::InvalidTimestamp)
    );
    assert_eq!(
        TimestampValue::new("2024-02-29T23:59:59Z").map(TimestampValue::as_str),
        Ok("2024-02-29T23:59:59Z")
    );
    assert_eq!(
        TimestampValue::new("2025-02-29T00:00:00Z"),
        Err(ServerRequestError::InvalidTimestamp)
    );
    assert_eq!(
        TimestampValue::new("2026-07-08T10:00:00.500Z"),
        Err(ServerRequestError::InvalidTimestamp)
    );
    assert_eq!(
        TimestampValue::new("2026-aa-08T10:00:00Z"),
        Err(ServerRequestError::InvalidTimestamp)
    );
}

#[test]
fn server_query_writer_serializes_zero_without_silent_empty_value() {
    let mut output = [0u8; 16];
    let written = super::shared::encode_server_query(&mut output, |encoder, first| {
        encoder.query_u64(first, "n", 0)
    });
    assert_eq!(written, Ok(3));
    let query = output
        .get(..3)
        .and_then(|bytes| core::str::from_utf8(bytes).ok());
    assert_eq!(query, Some("n=0"));
}

#[test]
fn server_metrics_validate_time_range_and_write_query() {
    let id = ServerId::new(42);
    let start = TimestampValue::new("2026-07-08T10:00:00Z");
    let end = TimestampValue::new("2026-07-08T11:00:00Z");
    let (Some(id), Ok(start), Ok(end)) = (id, start, end) else {
        unreachable!("security fixture construction failed");
    };
    let metrics = ServerMetricTypes::new(ServerMetricType::Cpu)
        .with(ServerMetricType::Disk)
        .with(ServerMetricType::Network)
        .with(ServerMetricType::Cpu);
    let request = ServerMetricsRequest::try_new(id, metrics, start, end).map(|request| {
        request.with_step(ServerMetricsStep::new(60).unwrap_or_else(|_| unreachable!()))
    });
    assert!(request.is_ok());
    let Ok(request) = request else {
        unreachable!("security fixture construction failed");
    };
    let mut output = [0u8; 128];
    let written = request.write_query(&mut output);
    assert_eq!(written, Ok(93));
    let query = output
        .get(..93)
        .and_then(|bytes| core::str::from_utf8(bytes).ok());
    assert_eq!(
        query,
        Some(
            "end=2026-07-08T11%3A00%3A00Z&step=60&start=2026-07-08T10%3A00%3A00Z&type=cpu%2Cdisk%2Cnetwork"
        )
    );

    assert_eq!(
        ServerMetricsRequest::try_new(
            id,
            ServerMetricTypes::new(ServerMetricType::Cpu),
            end,
            start
        ),
        Err(ServerRequestError::InvalidTimeRange)
    );
    assert_eq!(ServerMetricsStep::new(0), Err(ServerMetricsStepError));
}

#[test]
fn server_action_paths_match_api_matrix() {
    let server_id = ServerId::new(42);
    let action_id = ActionId::new(9);
    let mut output = [0u8; 96];
    let (Some(server_id), Some(action_id)) = (server_id, action_id) else {
        unreachable!("security fixture construction failed");
    };
    assert_eq!(
        ServerActionEndpoint::ListAll.write_path(&mut output),
        Ok(16)
    );
    assert_eq!(
        ServerActionEndpoint::Get(action_id).write_path(&mut output),
        Ok(18)
    );
    assert_eq!(
        ServerActionEndpoint::ListForServer(server_id).write_path(&mut output),
        Ok(19)
    );
    assert_eq!(
        ServerActionEndpoint::Start(server_id, ServerActionKind::ChangeDnsPtr)
            .write_path(&mut output),
        Ok(34)
    );
    let path = output
        .get(..34)
        .and_then(|bytes| core::str::from_utf8(bytes).ok());
    assert_eq!(path, Some("/servers/42/actions/change_dns_ptr"));
    assert_eq!(
        ServerActionEndpoint::Start(server_id, ServerActionKind::Shutdown).endpoint_group(),
        EndpointGroup::ServerActions
    );
}

#[test]
fn all_server_action_start_paths_match_api_matrix() {
    let server_id = ServerId::new(42);
    let cases = [
        (
            ServerActionKind::AddToPlacementGroup,
            "/servers/42/actions/add_to_placement_group",
        ),
        (
            ServerActionKind::AttachIso,
            "/servers/42/actions/attach_iso",
        ),
        (
            ServerActionKind::AttachToNetwork,
            "/servers/42/actions/attach_to_network",
        ),
        (
            ServerActionKind::ChangeAliasIps,
            "/servers/42/actions/change_alias_ips",
        ),
        (
            ServerActionKind::ChangeDnsPtr,
            "/servers/42/actions/change_dns_ptr",
        ),
        (
            ServerActionKind::ChangeProtection,
            "/servers/42/actions/change_protection",
        ),
        (
            ServerActionKind::ChangeType,
            "/servers/42/actions/change_type",
        ),
        (
            ServerActionKind::CreateImage,
            "/servers/42/actions/create_image",
        ),
        (
            ServerActionKind::DetachFromNetwork,
            "/servers/42/actions/detach_from_network",
        ),
        (
            ServerActionKind::DetachIso,
            "/servers/42/actions/detach_iso",
        ),
        (
            ServerActionKind::DisableBackup,
            "/servers/42/actions/disable_backup",
        ),
        (
            ServerActionKind::DisableRescue,
            "/servers/42/actions/disable_rescue",
        ),
        (
            ServerActionKind::EnableBackup,
            "/servers/42/actions/enable_backup",
        ),
        (
            ServerActionKind::EnableRescue,
            "/servers/42/actions/enable_rescue",
        ),
        (ServerActionKind::Poweroff, "/servers/42/actions/poweroff"),
        (ServerActionKind::Poweron, "/servers/42/actions/poweron"),
        (ServerActionKind::Reboot, "/servers/42/actions/reboot"),
        (ServerActionKind::Rebuild, "/servers/42/actions/rebuild"),
        (
            ServerActionKind::RemoveFromPlacementGroup,
            "/servers/42/actions/remove_from_placement_group",
        ),
        (
            ServerActionKind::RequestConsole,
            "/servers/42/actions/request_console",
        ),
        (ServerActionKind::Reset, "/servers/42/actions/reset"),
        (
            ServerActionKind::ResetPassword,
            "/servers/42/actions/reset_password",
        ),
        (ServerActionKind::Shutdown, "/servers/42/actions/shutdown"),
    ];
    let Some(server_id) = server_id else {
        unreachable!("security fixture construction failed");
    };
    for (kind, expected) in cases {
        let mut output = [0u8; 96];
        let written = ServerActionEndpoint::Start(server_id, kind).write_path(&mut output);
        assert_eq!(written, Ok(expected.len()));
        let path = output
            .get(..expected.len())
            .and_then(|bytes| core::str::from_utf8(bytes).ok());
        assert_eq!(path, Some(expected));
    }
}

#[test]
fn server_actions_validate_body_requirements_and_dns_ptr_intent() {
    let ip = TextValue::new("2001:db8::1");
    let Ok(ip) = ip else {
        unreachable!("security fixture construction failed");
    };
    assert_eq!(
        ServerActionRequest::change_dns_ptr(ip, DnsPtrIntent::Reset),
        ServerActionRequest::ChangeDnsPtr {
            ip,
            dns_ptr: DnsPtrIntent::Reset,
        }
    );

    assert_eq!(
        ServerActionRequest::empty(ServerActionKind::Rebuild),
        Err(ServerRequestError::ActionBodyRequired)
    );
    assert!(ServerActionRequest::empty(ServerActionKind::Poweroff).is_ok());
    let network = ServerResourceId::new(7);
    let Some(network) = network else {
        unreachable!("security fixture construction failed");
    };
    assert_eq!(
        ServerActionRequest::change_alias_ips(network, &[]),
        Err(ServerRequestError::EmptyAliasIps)
    );

    assert_eq!(ServerImageType::Snapshot, ServerImageType::Snapshot);
}

#[test]
fn prepared_alias_ip_replacements_require_a_nonempty_list() {
    use cloud_sdk::operation::{PreparationStorage, PrepareOperation};

    use crate::prepared::{HetznerPreparationError, HetznerPreparedOperation};

    let server = ServerId::new(42).unwrap_or_else(|| unreachable!());
    let network = ServerResourceId::new(7).unwrap_or_else(|| unreachable!());
    let endpoint = ServerActionEndpoint::Start(server, ServerActionKind::ChangeAliasIps);
    let mut target = [0xa5; 64];
    let mut body = [0xa5; 64];
    let empty = ServerActionRequest::ChangeAliasIps {
        network,
        alias_ips: &[],
    };
    assert!(matches!(
        HetznerPreparedOperation::json(endpoint, empty)
            .prepare(PreparationStorage::new(&mut target, &mut body)),
        Err(HetznerPreparationError::Body)
    ));
    assert_eq!(target, [0; 64]);
    assert_eq!(body, [0; 64]);

    let ips = [TextValue::new("10.0.0.2").unwrap_or_else(|_| unreachable!())];
    let request =
        ServerActionRequest::change_alias_ips(network, &ips).unwrap_or_else(|_| unreachable!());
    let prepared = HetznerPreparedOperation::json(endpoint, request)
        .prepare(PreparationStorage::new(&mut target, &mut body))
        .unwrap_or_else(|_| unreachable!());
    assert_eq!(
        prepared.transport_request().body(),
        br#"{"alias_ips":["10.0.0.2"],"network":7}"#
    );
}

struct DebugBuffer {
    bytes: [u8; 512],
    len: usize,
}

impl DebugBuffer {
    const fn new() -> Self {
        Self {
            bytes: [0u8; 512],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(self.bytes.get(..self.len).unwrap_or_default()).unwrap_or_default()
    }
}

impl Write for DebugBuffer {
    fn write_str(&mut self, value: &str) -> core::fmt::Result {
        let end = self.len.checked_add(value.len()).ok_or(core::fmt::Error)?;
        let target = self.bytes.get_mut(self.len..end).ok_or(core::fmt::Error)?;
        target.copy_from_slice(value.as_bytes());
        self.len = end;
        Ok(())
    }
}
