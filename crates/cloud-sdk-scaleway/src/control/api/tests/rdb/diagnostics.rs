use super::*;
use crate::{endpoint::S3Address, identity::BucketName};

#[test]
fn no_implicit_retrieval_and_exact_storage_comparison() -> Result<()> {
    let archive = get(
        GetInstanceLog::request(LOG)?,
        &format!("logs/{LOG}"),
        &log(),
    );
    let export = get(
        GetDatabaseBackup::request(BACKUP)?,
        &format!("backups/{BACKUP}"),
        &backup(),
    );
    let now = Timestamp::parse(START)?;
    let address = S3Address::Path(ok(BucketName::new("archive")));
    let mut scratch = [0; 256];
    let expected = ok(Destination::s3(
        ok(ProjectId::new(PROJECT)),
        Region::FrPar,
        address,
        &mut scratch,
    ));
    let target = ok(expected.bind(ok(RequestTarget::new(OBJECT))));
    archive.data()?.verify_rdb_log(id(LOG), now, target)?;
    export.data()?.verify_rdb_backup(id(BACKUP), now, target)?;
    assert_eq!(
        archive.data()?.verify_rdb_log(id(DB), now, target),
        Err(ContractError::Scope)
    );
    assert_eq!(
        export
            .data()?
            .verify_rdb_backup(id(BACKUP), Timestamp::parse(END)?, target),
        Err(ContractError::Value)
    );
    let reordered = ok(expected.bind(ok(RequestTarget::new(
        "/archive/export.bin?version=2&part=1",
    ))));
    assert_eq!(
        archive.data()?.verify_rdb_log(id(LOG), now, reordered),
        Err(ContractError::Scope)
    );
    let mut other = [0; 256];
    let elsewhere = ok(Destination::s3(
        ok(ProjectId::new(PROJECT)),
        Region::NlAms,
        address,
        &mut other,
    ));
    let wrong = ok(elsewhere.bind(ok(RequestTarget::new(OBJECT))));
    assert_eq!(
        export.data()?.verify_rdb_backup(id(BACKUP), now, wrong),
        Err(ContractError::Scope)
    );
    let pending = get(
        GetInstanceLog::request(LOG)?,
        &format!("logs/{LOG}"),
        &log().replace("ready", "new_state"),
    );
    assert_eq!(
        pending.data()?.verify_rdb_log(id(LOG), now, target),
        Err(ContractError::Scope)
    );
    Ok(())
}

#[test]
fn unpaged_log_metadata_and_daily_details() -> Result<()> {
    let _ = get(
        ListInstanceLogs::request(DB)?.with(ListInstanceLogs::ORDER_BY, "created_at_desc")?,
        &format!("instances/{DB}/logs?order_by=created_at_desc"),
        &format!(r#"{{"instance_logs":[{}]}}"#, log()),
    );
    let data =
        r#"{"details":[{"log_name":"postgresql.2026-01-01.log","size":"18446744073709551615"}]}"#;
    let out = get(
        ListInstanceLogsDetails::request(DB)?,
        &format!("instances/{DB}/logs-details"),
        data,
    );
    let list = out
        .data()?
        .get(ListInstanceLogsDetailsResponse::DETAILS)?
        .required()?;
    let item = list.iter().next().ok_or(ContractError::Missing)??;
    assert_eq!(
        item.get(ListInstanceLogsDetailsResponseInstanceLogDetail::SIZE)?
            .required()?,
        u64::MAX
    );
    Ok(())
}

pub(super) const FILE: &str =
    r#"{"name":"ca.crt","content_type":"application/x-pem-file","content":"Y2VydA=="}"#;

#[test]
fn certificate_file_is_json_and_scoped_bytes_are_cleared() -> Result<()> {
    let reply = get(
        GetInstanceCertificate::request(DB)?,
        &format!("instances/{DB}/certificate"),
        FILE,
    );
    let mut scratch = [1; 64];
    assert!(reply.with_rdb_certificate(&mut scratch, |bytes| bytes == b"cert")?);
    assert_eq!(scratch, [0; 64]);
    let mut short = [1; 2];
    assert_eq!(
        reply.with_rdb_certificate(&mut short, |_| ()),
        Err(ContractError::Limit)
    );
    assert_eq!(short, [0; 2]);
    assert_eq!(format!("{reply:?}"), "ControlResponse([redacted])");
    Ok(())
}

#[test]
fn exact_metric_tuple_and_timestamp_bounds() -> Result<()> {
    let req = GetInstanceMetrics::request(DB)?
        .with(GetInstanceMetrics::START_DATE, START)?
        .with(GetInstanceMetrics::END_DATE, END)?
        .with(GetInstanceMetrics::METRIC_NAME, "disk bytes")?;
    let path = format!(
        "instances/{DB}/metrics?start_date=2026-01-01T00%3A00%3A00Z&end_date=2026-01-02T00%3A00%3A00Z&metric_name=disk%20bytes"
    );
    let data = format!(
        r#"{{"timeseries":[{{"name":"disk bytes","points":[["{START}",9007199254740993],["{END}",1.250]],"metadata":{{"node":"db-1"}}}}]}}"#
    );
    let reply = get(req, &path, &data);
    let series = reply.data()?.get(InstanceMetrics::TIMESERIES)?.required()?;
    let line = series.iter().next().ok_or(ContractError::Missing)??;
    let points = line.get(TimeSeries::POINTS)?.required()?;
    let mut iter = points.iter();
    let first = iter.next().ok_or(ContractError::Missing)??;
    assert!(first.timestamp() == Timestamp::parse(START)?);
    assert!(first.sample().inspect(|n| n == "9007199254740993")?);
    assert!(
        iter.next()
            .ok_or(ContractError::Missing)??
            .sample()
            .inspect(|v| v == "1.250")?
    );
    Ok(())
}

#[test]
fn no_raw_certificate_archive_or_untrusted_handoff() -> Result<()> {
    for value in [
        FILE.replace("Y2VydA==", "/not-base64"),
        FILE.replace("Y2VydA==", ""),
        FILE.replace("ca.crt", "../ca.crt"),
        FILE.replace("application/x-pem-file", "text/html"),
        String::from(r#"{"download_url":"https://example.test/other"}"#),
        String::from("non-json"),
    ] {
        regional().rejects_body(
            &GetInstanceCertificate::request(DB)?,
            &format!("{BASE}/instances/{DB}/certificate"),
            &value,
        );
    }
    for link in [
        "http://example.test/archive",
        "https://user@example.test/archive",
        "https://example.test/archive#fragment",
        "https://127.0.0.1/log",
        "https://example.test/../log",
        "https://example.test/%0d",
    ] {
        regional().rejects_body(
            &GetInstanceLog::request(LOG)?,
            &format!("{BASE}/logs/{LOG}"),
            &log().replace(DOWNLOAD, link),
        );
        regional().rejects_body(
            &GetDatabaseBackup::request(BACKUP)?,
            &format!("{BASE}/backups/{BACKUP}"),
            &backup().replace(DOWNLOAD, link),
        );
    }
    regional().rejects_body(
        &ListInstanceLogsDetails::request(DB)?,
        &format!("{BASE}/instances/{DB}/logs-details"),
        r#"{"details":[{"log_name":"../remote.log","size":1}]}"#,
    );
    Ok(())
}

#[test]
fn metrics_reject_invalid_windows_cardinality_and_non_finite_samples() -> Result<()> {
    let cx = regional();
    cx.rejects(
        &GetInstanceMetrics::request(DB)?
            .with(GetInstanceMetrics::START_DATE, END)?
            .with(GetInstanceMetrics::END_DATE, START)?,
        ContractError::Combination,
    );
    let req = GetInstanceMetrics::request(DB)?.with(GetInstanceMetrics::START_DATE, START)?;
    let path = format!("{BASE}/instances/{DB}/metrics?start_date=2026-01-01T00%3A00%3A00Z");
    for points in [
        format!(r#"["{START}"]"#),
        format!(r#"["{START}",1e9999]"#),
        format!(r#"["{START}","42"]"#),
        format!(r#"["{START}",1],["{START}",2]"#),
        String::from(r#"["2025-12-31T23:59:59Z",0]"#),
    ] {
        let data = format!(r#"{{"timeseries":[{{"name":"connections","points":[{points}]}}]}}"#);
        cx.rejects_body(&req, &path, &data);
    }
    let series = alloc::vec![r#"{"name":"disk","points":[]}"#;257].join(",");
    let data = format!(r#"{{"timeseries":[{series}]}}"#);
    let headers = [RequestHeader::accept(MediaType::JSON)];
    let expected = ExpectedRequest::new(Method::Get, ok(RequestTarget::new(&path)))
        .with_headers(ok(RequestHeaders::new(&headers)));
    let received = ResponseFixture::success(ok(FixtureBody::new(data.as_bytes())))
        .with_content_type("application/json");
    let exchanges = [MockExchange::new(expected, received)];
    let client = cx.client::<GetInstanceMetrics>(&exchanges);
    let mut buffer = alloc::vec![1;data.len()];
    let result = client.read_blocking(&req, cx.intent, WALL, &mut buffer, &mut [1; 1024]);
    assert!(matches!(
        result,
        Err(CallError::Decode(ContractError::Limit))
    ));
    assert!(buffer.iter().all(|b| *b == 0));
    assert!(client.transport.is_complete());
    Ok(())
}
