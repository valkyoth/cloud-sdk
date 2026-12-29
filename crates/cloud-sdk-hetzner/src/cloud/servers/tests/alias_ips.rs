use cloud_sdk::Method;
use cloud_sdk::operation::{PreparationStorage, PrepareOperation};

use super::{
    ServerActionEndpoint, ServerActionKind, ServerActionRequest, ServerId, ServerResourceId,
    TextValue,
};
use crate::association::operations::{ChangeServerAliasIps, DetachServerFromNetwork};
use crate::association::{AssociatedOperation, PermitClass};
use crate::cloud::servers::actions::ClearAliasIps;
use crate::prepared::{HetznerPreparationError, HetznerPreparedOperation};

const CLEAR_BODY: &[u8] = br#"{"alias_ips":[],"network":7}"#;

#[test]
fn prepared_alias_ip_replacements_require_a_nonempty_list() {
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

#[test]
fn explicit_clear_preserves_server_network_and_mutation_policy() -> Result<(), &'static str> {
    let server = ServerId::new(42).ok_or("server ID")?;
    let network = ServerResourceId::new(7).ok_or("network ID")?;
    let endpoint = ServerActionEndpoint::Start(server, ServerActionKind::ChangeAliasIps);
    let operation = AssociatedOperation::<ChangeServerAliasIps, _, _, _>::json(
        endpoint,
        ClearAliasIps::new(network),
    )
    .map_err(|_| "clear association")?;

    let mut target = [0xa5; 64];
    let mut body = [0xa5; CLEAR_BODY.len()];
    let prepared = operation
        .prepare_typed(PreparationStorage::new(&mut target, &mut body))
        .map_err(|_| "clear preparation")?;
    assert_eq!(prepared.association().permit(), PermitClass::Mutation);
    let request = prepared.as_untyped().transport_request();
    assert_eq!(request.method(), Method::Post);
    assert_eq!(
        request.target().as_str(),
        "/servers/42/actions/change_alias_ips"
    );
    assert_eq!(request.body(), CLEAR_BODY);
    Ok(())
}

#[test]
fn explicit_clear_rejects_mismatched_actions_and_short_buffers() -> Result<(), &'static str> {
    let server = ServerId::new(42).ok_or("server ID")?;
    let network = ServerResourceId::new(7).ok_or("network ID")?;
    let clear = ClearAliasIps::new(network);
    let wrong = ServerActionEndpoint::Start(server, ServerActionKind::DetachFromNetwork);
    assert!(AssociatedOperation::<DetachServerFromNetwork, _, _, _>::json(wrong, clear).is_err());
    let mut target = [0xa5; 64];
    let mut body = [0xa5; 64];
    assert!(matches!(
        HetznerPreparedOperation::json(wrong, clear)
            .prepare(PreparationStorage::new(&mut target, &mut body)),
        Err(HetznerPreparationError::OperationMismatch)
    ));
    assert_eq!(target, [0; 64]);
    assert_eq!(body, [0; 64]);

    let endpoint = ServerActionEndpoint::Start(server, ServerActionKind::ChangeAliasIps);
    let mut target = [0xa5; 64];
    let mut short = [0xa5; CLEAR_BODY.len() - 1];
    assert!(matches!(
        HetznerPreparedOperation::json(endpoint, clear)
            .prepare(PreparationStorage::new(&mut target, &mut short)),
        Err(HetznerPreparationError::Body)
    ));
    assert_eq!(target, [0; 64]);
    assert!(short.iter().all(|&byte| byte == 0));
    Ok(())
}
