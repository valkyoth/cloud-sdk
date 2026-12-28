//! Single-block Mimir SAMPLES responses against a fixed query.
use crate::{binary, fixture};

use cloud_sdk_scaleway::{
    cockpit::remote_read::{Matcher, Prepared, Query},
    endpoint::CockpitKind,
};
use fixture::{BOUNDS, source};

fn selectors(name: &str) -> bool {
    let labels = [Matcher::equal("__name__", name)];
    let queries = [Query {
        start_ms: 1,
        end_ms: 2,
        matchers: &labels,
    }];
    let mut storage = [0xa5; 2048];
    let accepted = if let Ok(p) =
        Prepared::new(source(CockpitKind::Metrics), &queries, BOUNDS, &mut storage)
    {
        assert_eq!(p.query_count(), 1);
        assert!(p.body_len() > 0 && p.body_len() <= 2048);
        assert!(!name.is_empty() && name.len() <= 1024 && name.is_ascii());
        true
    } else {
        false
    };
    assert!(storage.iter().all(|v| *v == 0));
    accepted
}

pub fn exercise(data: &[u8]) -> bool {
    if let Some(name) = data.strip_prefix(b"metric:") {
        return core::str::from_utf8(name).is_ok_and(selectors);
    }
    let Some(input) = binary::bytes(data) else {
        return false;
    };
    let labels = [Matcher::equal("__name__", "up")];
    let queries = [Query {
        start_ms: 1,
        end_ms: 2,
        matchers: &labels,
    }];
    let mut storage = [0xa5; 96];
    let prepared = Prepared::new(source(CockpitKind::Metrics), &queries, BOUNDS, &mut storage)
        .expect("one query");
    assert_eq!(format!("{prepared:?}"), "RemoteRead([redacted])");
    let result = prepared.decode_block(&input);
    assert!(storage.iter().all(|v| *v == 0));
    let Ok(reply) = result else { return false };
    assert_eq!(format!("{reply:?}"), "RemoteReadResponse([redacted])");
    assert_eq!(reply.results().len(), 1);
    let series = reply.results()[0].series();
    assert!(series.len() <= BOUNDS.items);
    let mut points = 0;
    for row in series {
        assert!((1..=64).contains(&row.labels().len()));
        for pair in row.labels().windows(2) {
            assert!(pair[0].with_pair(|a, _| pair[1].with_pair(|b, _| a < b)));
        }
        assert!(
            row.labels()
                .iter()
                .any(|label| label.with_pair(|k, v| k == "__name__" && v == "up"))
        );
        assert!(!row.samples().is_empty());
        let mut previous = 0;
        for sample in row.samples() {
            assert!(sample.timestamp_ms() > previous && sample.timestamp_ms() <= 2);
            previous = sample.timestamp_ms();
            points += 1;
        }
    }
    assert!(points <= BOUNDS.points);
    true
}
