use super::*;

// An inert ASN.1 framing fixture inside certificate PEM and std.File base64,
// not a usable certificate or key.
const CONTENT: &str = concat!(
    "LS0tLS1CRUdJTiBDRVJUSUZJQ0FURS0tLS0tCk1FQXdQZ0FBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFB",
    "QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUEKLS0tLS1FTkQgQ0VSVElGSUNBVEUtLS0tLQo="
);
const START: &str = "2026-03-05T00:00:00Z";
const END: &str = "2026-03-05T00:10:00Z";

fn file() -> String {
    format!(
        r#"{{"name":"SSL_redis-cache.pem","content_type":"application/x-pem-file","content":"{CONTENT}"}}"#
    )
}

#[test]
fn certificate_is_a_protected_json_file_and_rotation_is_a_separate_action() -> Result<()> {
    let observed = read(&cluster())?;
    let evidence = RedisReview::for_cluster::<GetClusterCertificate>(&observed);
    let path = format!("{BASE}/clusters/{ID}/certificate");
    let reply = approved(&evidence).exchange(
        GetClusterCertificate::request(ID)?,
        Method::Get,
        &path,
        None,
        &file(),
    );
    let encoded = reply.data()?.get(File::CONTENT)?.required()?;
    assert_eq!(format!("{encoded:?}"), "Observed([redacted])");
    assert!(encoded.inspect(|v| v == CONTENT)?);
    let renew = RenewClusterCertificate::request(ID)?;
    approved(&evidence).rejects(&renew, ContractError::Intent);
    let evidence = RedisReview::for_cluster::<RenewClusterCertificate>(&observed);
    approved(&evidence).rejects(&renew, ContractError::Intent);
    let _ = approved(&evidence.effects(&[RotateCertificate])).exchange(
        renew,
        Method::Post,
        &format!("{BASE}/clusters/{ID}/renew-certificate"),
        Some("{}"),
        &cluster().replace("ready", "configuring"),
    );
    Ok(())
}

#[test]
fn certificate_requires_tls_and_rejects_bad_envelopes() -> Result<()> {
    let no_tls = read(&cluster().replace(r#""tls_enabled":true"#, r#""tls_enabled":false"#))?;
    let request = GetClusterCertificate::request(ID)?;
    approved(&RedisReview::for_cluster::<GetClusterCertificate>(&no_tls))
        .rejects(&request, ContractError::Combination);
    let observed = read(&cluster())?;
    let evidence = RedisReview::for_cluster::<GetClusterCertificate>(&observed);
    let path = format!("{BASE}/clusters/{ID}/certificate");
    for invalid in [
        file().replace(CONTENT, "a!"),
        file().replace(CONTENT, "YWJj"),
        file().replace("SSL_redis-cache.pem", "../unexpected"),
        file().replace("SSL_redis-cache.pem", "SSL_redis-unrelated.pem"),
        file().replace("application/x-pem-file", "text/html"),
    ] {
        approved(&evidence).rejects_body(&request, &path, &invalid);
    }
    Ok(())
}

#[test]
fn metrics_preserve_original_decimal_and_check_time_range_and_labels() -> Result<()> {
    let observed = read(&cluster())?;
    let evidence = RedisReview::for_cluster::<GetClusterMetrics>(&observed);
    let cx = approved(&evidence);
    let request = GetClusterMetrics::request(ID)?
        .with(GetClusterMetrics::START_AT, START)?
        .with(GetClusterMetrics::END_AT, END)?
        .with(GetClusterMetrics::METRIC_NAME, "cpu")?;
    let path = format!(
        "{BASE}/clusters/{ID}/metrics?start_at=2026-03-05T00%3A00%3A00Z&end_at=2026-03-05T00%3A10%3A00Z&metric_name=cpu"
    );
    let reply = format!(
        r#"{{"timeseries":[{{"name":"cpu","points":[["{START}",1.50e-3],["{END}",2]],"metadata":{{"cluster_id":"{ID}"}}}}]}}"#
    );
    for invalid in [
        reply.replace(END, START),
        reply.replace(END, "2026-03-05T00:10:01Z"),
        reply.replace("cpu", "memory"),
        reply.replace("1.50e-3", "1e999"),
        reply.replace(ID, OTHER),
    ] {
        cx.rejects_body(&request, &path, &invalid);
    }
    let response = cx.exchange(request, Method::Get, &path, None, &reply);
    let series = response
        .data()?
        .get(ClusterMetricsResponse::TIMESERIES)?
        .required()?;
    let first = series.iter().next().ok_or(ContractError::Missing)??;
    let points = first.get(TimeSeries::POINTS)?.required()?;
    let point = points.iter().next().ok_or(ContractError::Missing)??;
    assert!(point.sample().inspect(|value| value == "1.50e-3")?);
    cx.rejects(
        &GetClusterMetrics::request(ID)?
            .with(GetClusterMetrics::START_AT, END)?
            .with(GetClusterMetrics::END_AT, START)?,
        ContractError::Combination,
    );
    Ok(())
}

#[test]
fn metric_metadata_limits_and_scope_are_not_bypassed_by_an_empty_series() -> Result<()> {
    let old = read(&cluster())?;
    let review = RedisReview::for_cluster::<GetClusterMetrics>(&old);
    let cx = approved(&review);
    let request = GetClusterMetrics::request(ID)?;
    let path = format!("{BASE}/clusters/{ID}/metrics");
    let entries = (0..65)
        .map(|i| format!(r#""key{i}":"x""#))
        .collect::<alloc::vec::Vec<_>>()
        .join(",");
    for metadata in [
        entries,
        format!(r#""project_id":"{OTHER}""#),
        String::from(r#""zone":"nl-ams-2""#),
    ] {
        let body = format!(
            r#"{{"timeseries":[{{"name":"sample","points":[],"metadata":{{{metadata}}}}}]}}"#
        );
        cx.rejects_body(&request, &path, &body);
    }
    let _ = cx.exchange(request, Method::Get, &path, None, r#"{"timeseries":[]}"#);
    Ok(())
}
