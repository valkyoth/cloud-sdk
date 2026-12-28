use super::*;
use crate::wire::scalar::Timestamp;

const START: &str = "2026-03-01T10:00:00Z";
const QUERY: &str = "?start_date=2026-03-01T10%3A00%3A00Z";

fn window() -> Result<Window> {
    Ok(Window {
        start: Timestamp::parse(START)?,
        through: Timestamp::parse("2026-03-01T10:15:00Z")?,
        samples: 2,
    })
}

fn samples() -> String {
    format!(
        r#"{{"metrics":[{{"name":"events","metadata":{{"hub_id":"{HUB}"}},"points":[["{START}",1],["2026-03-01T10:10:00Z",2.5]]}}]}}"#
    )
}

#[test]
fn diagnostic_samples_are_bounded_and_exact() -> Result<()> {
    let w = window()?;
    let hub = approved::<GetHubMetrics>(Action::HubMetrics(w));
    let path = format!("{BASE}/hubs/{HUB}/metrics{QUERY}");
    let query = || GetHubMetrics::request(HUB)?.with(GetHubMetrics::START_DATE, START);
    let response = cx(&hub).exchange(query()?, Method::Get, &path, None, &samples());
    let series = response
        .data()?
        .get(GetHubMetricsResponse::METRICS)?
        .required()?;
    let first = series.iter().next().ok_or(ContractError::Missing)??;
    let points = first.get(TimeSeries::POINTS)?.required()?;
    let sample = points.iter().last().ok_or(ContractError::Missing)??;
    assert!(sample.sample().inspect(|s| s == "2.5")?);
    let values = samples()
        .replace("events", "activity")
        .replace("\"hub_id\"", &format!(r#""device_id":"{DEVICE}","hub_id""#));
    let _ = cx(&approved::<GetDeviceMetrics>(Action::DeviceMetrics(
        id(DEVICE),
        w,
    )))
    .exchange(
        GetDeviceMetrics::request(DEVICE)?.with(GetDeviceMetrics::START_DATE, START)?,
        Method::Get,
        &format!("{BASE}/devices/{DEVICE}/metrics{QUERY}"),
        None,
        &values,
    );
    for bad in [
        samples().replace("10:10", "10:00"),
        samples().replace("10:10", "11:10"),
        samples().replace("2.5", "1e999"),
        samples().replace("2.5", "2.5,4"),
        samples().replace(HUB, OTHER),
    ] {
        cx(&hub).rejects_body(&query()?, &path, &bad);
    }
    let one = approved::<GetHubMetrics>(Action::HubMetrics(Window { samples: 1, ..w }));
    cx(&one).rejects_body(&query()?, &path, &samples());
    cx(&one).rejects(&GetHubMetrics::request(HUB)?, ContractError::Missing);
    let bad = approved::<GetHubMetrics>(Action::HubMetrics(Window {
        samples: 16_385,
        ..w
    }));
    cx(&bad).rejects(&query()?, ContractError::Limit);
    let swapped = approved::<GetHubMetrics>(Action::HubMetrics(Window {
        through: w.start,
        ..w
    }));
    cx(&swapped).rejects(&query()?, ContractError::Value);
    Ok(())
}
