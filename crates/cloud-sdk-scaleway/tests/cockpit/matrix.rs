extern crate alloc;
use super::*;

#[test]
fn every_concrete_operation_in_three_modes() {
    let mut checked = Vec::new();
    let alerts = selection::notifications();
    for &action in Action::ALL {
        let request = selection::request(action, &alerts);
        assert_eq!(ok(request.action()), action);
        let source = source(action.descriptor().kind);
        let mut issuer_host = [0; 253];
        let mut audience = [0; 512];
        let owner = owner(source, &mut issuer_host, &mut audience);
        let mut client = ok(Session::new(source, GRANTS, &owner, now().monotonic, 0));
        let mut host = [0; 253];
        let mut storage = [0; 4096];
        let mut buffers = Buffers::new();
        let initial = prepared(request, &mut storage);
        let (media, body) = replies::reply(action);
        let mock = Mock::new(&mut host, &initial, media, body);
        if matches!(
            initial.content_type(),
            Some("application/yaml" | "application/json")
        ) {
            let _: serde_json::Value = ok(serde_json::from_slice(initial.body()));
        }
        let first = client.submit_blocking(
            &mock,
            initial,
            next_nonce(&client),
            budget(action),
            now,
            buffers.scratch(),
        );
        assert_eq!(
            first.as_ref().map(|reply| reply.action),
            Ok(action),
            "{action:?}"
        );
        assert_eq!(client.high_water_mark(), 1);
        buffers.cleared();
        assert_eq!(storage, [0; 4096]);
        let second = send(client.submit_async(
            &mock,
            prepared(request, &mut storage),
            next_nonce(&client),
            budget(action),
            now,
            buffers.scratch(),
        ));
        assert_eq!(
            second.as_ref().map(|reply| reply.action),
            Ok(action),
            "{action:?}"
        );
        assert_eq!(client.high_water_mark(), 2);
        buffers.cleared();
        let local = alloc::rc::Rc::new(now());
        let third = ready(client.submit_local_async(
            &mock,
            prepared(request, &mut storage),
            next_nonce(&client),
            budget(action),
            || *local,
            buffers.scratch(),
        ));
        assert_eq!(
            third.as_ref().map(|reply| reply.action),
            Ok(action),
            "{action:?}"
        );
        buffers.cleared();
        assert_eq!(storage, [0; 4096]);
        assert_eq!(mock.calls(), 3);
        assert_eq!(client.high_water_mark(), 3);
        assert_eq!(
            client.last_submission(),
            Some(Submission {
                action,
                nonce: 3,
                delivery: Delivery::Checked,
                phase: DeliveryPhase::ResponseStarted,
                completion: Completion::Checked,
                status: Some(action.descriptor().status),
            })
        );
        checked.push((action, mock.received_target()));
    }
    confirm(checked);
}

fn confirm(mut verified: Vec<(Action, String)>) {
    assert_eq!(verified.len(), 68);
    let mut matched = Vec::new();
    let rows = include_str!("observed.tsv");
    assert_eq!(rows.lines().count(), 55);
    for line in rows.lines() {
        let mut fields = line.split('\t');
        let (Some(key), Some(method), Some(labels), Some(digest), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            unreachable!("invalid fixture table")
        };
        assert_eq!(digest.len(), 64);
        for label in labels.split(',') {
            let at = verified
                .iter()
                .position(|(action, _)| format!("{action:?}").eq_ignore_ascii_case(label))
                .unwrap_or_else(|| unreachable!("missing checked operation {label}"));
            let (action, actual) = verified.swap_remove(at);
            assert!(!matched.contains(&action));
            matched.push(action);
            let d = action.descriptor();
            let prefix = format!("cockpit/{}/{}", d.kind.label(), d.method.as_str());
            assert_eq!(method, d.method.as_str());
            let pattern = key
                .strip_prefix(&prefix)
                .unwrap_or_else(|| unreachable!("route mismatch"));
            let bare = actual.split('?').next().unwrap_or_else(|| unreachable!());
            for path in [bare, d.template] {
                match pattern.split_once('*') {
                    Some((head, tail)) => assert!(
                        path.strip_prefix(head)
                            .and_then(|part| part.strip_suffix(tail))
                            .is_some_and(|inner| !inner.is_empty())
                    ),
                    None => assert_eq!(path, pattern),
                }
            }
        }
    }
    assert!(verified.is_empty());
}
