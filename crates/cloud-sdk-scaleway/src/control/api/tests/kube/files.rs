use super::*;

const FILE: &str = r#"{"name":"cluster.yaml","content_type":"application/yaml","content":"YXBpVmVyc2lvbjogdjEKa2luZDogQ29uZmlnCg=="}"#;

#[test]
fn kubeconfig_is_scoped_redacted_and_transient() -> Result<()> {
    let path = format!("{ROOT}/clusters/{CLUSTER}/kubeconfig?redacted=true&endpoint=vpc");
    let r = review::<GetClusterKubeConfig>().kubeconfig(false, true);
    let response = approved(&r).exchange(
        GetClusterKubeConfig::request(CLUSTER)?
            .with(GetClusterKubeConfig::REDACTED, true)?
            .with(GetClusterKubeConfig::ENDPOINT, "vpc")?,
        Method::Get,
        &path,
        None,
        FILE,
    );
    let mut buffer = [0x55; 128];
    assert!(response.with_kubeconfig(&mut buffer, |v| v == "apiVersion: v1\nkind: Config\n")?);
    assert!(buffer.iter().all(|b| *b == 0));
    let mut small = [1; 12];
    assert_eq!(
        response.with_kubeconfig(&mut small, |_| ()),
        Err(ContractError::Limit)
    );
    assert_eq!(small, [0; 12]);
    let content = response.data()?.get(File::CONTENT)?.required()?;
    assert_eq!(format!("{content:?}"), "Observed([redacted])");
    let request = GetClusterKubeConfig::request(CLUSTER)?
        .with(GetClusterKubeConfig::REDACTED, true)?
        .with(GetClusterKubeConfig::ENDPOINT, "vpc")?;
    for wrong in [
        FILE.replace("\"content\"", "\"other\""),
        FILE.replace("Cg==", "!!"),
        FILE.replace("\"name\"", r#""content":"AA==","name""#),
        FILE.replace("\"name\"", &format!(r#""cluster_id":"{POOL}","name""#)),
        FILE.replace("\"name\"", r#""region":"nl-ams","name""#),
        String::from(r#"{"content":""}"#),
    ] {
        approved(&r).rejects_body(&request, &path, &wrong);
    }
    let raw = GetClusterKubeConfig::request(CLUSTER)?;
    approved(&r).rejects(&raw, ContractError::Intent);
    approved(&review::<GetClusterKubeConfig>().kubeconfig(false, false))
        .rejects(&raw, ContractError::Intent);
    let nonsensitive = Case {
        intent: Intent::default().kubernetes(&r),
        ..cx()
    };
    nonsensitive.rejects(&request, ContractError::Intent);
    Ok(())
}

#[test]
fn binary_pool_data_and_exact_key_binding() -> Result<()> {
    let path = format!("{ROOT}/pools/{POOL}/user-data");
    let list = review::<ListUserData>().pool(id(POOL));
    let _ = approved(&list).exchange(
        ListUserData::request(POOL)?,
        Method::Get,
        &path,
        None,
        r#"{"user_data":[{"key":"bootstrap"}]}"#,
    );
    approved(&list).rejects_body(
        &ListUserData::request(POOL)?,
        &path,
        r#"{"user_data":[{"key":"../key"}]}"#,
    );
    approved(&list).rejects_body(
        &ListUserData::request(POOL)?,
        &path,
        r#"{"user_data":[{"key":"bootstrap","content":"AP8="}]}"#,
    );
    let r = review::<GetUserData>()
        .pool(id(POOL))
        .user_data_key("bootstrap");
    let response = approved(&r).exchange(
        GetUserData::request(POOL, "bootstrap")?,
        Method::Get,
        &format!("{path}/bootstrap"),
        None,
        r#"{"content":"AP8=","content_type":"application/octet-stream","name":"bootstrap"}"#,
    );
    let mut buffer = [0xff; 64];
    assert!(response.with_pool_user_data(&mut buffer, |v| v == [0, 255])?);
    assert_eq!(buffer, [0; 64]);
    approved(&r).rejects(
        &GetUserData::request(POOL, "different")?,
        ContractError::Scope,
    );
    approved(&r).rejects(&GetUserData::request(POOL, "../key")?, ContractError::Value);
    approved(&r).rejects(
        &GetUserData::request(NODE, "bootstrap")?,
        ContractError::Scope,
    );
    Ok(())
}

#[test]
fn malformed_file_text_never_enters_callback() -> Result<()> {
    let path = format!("{ROOT}/clusters/{CLUSTER}/kubeconfig?redacted=true");
    let r = review::<GetClusterKubeConfig>().kubeconfig(false, false);
    for data in ["AP8=", "IA==", "YQBi"] {
        let response = approved(&r).exchange(
            GetClusterKubeConfig::request(CLUSTER)?.with(GetClusterKubeConfig::REDACTED, true)?,
            Method::Get,
            &path,
            None,
            &format!(r#"{{"content":"{data}"}}"#),
        );
        let mut buffer = [1; 16];
        let mut entered = false;
        assert_eq!(
            response.with_kubeconfig(&mut buffer, |_| entered = true),
            Err(ContractError::Value)
        );
        assert!(!entered);
        assert!(buffer.iter().all(|b| *b == 0));
    }
    Ok(())
}

#[test]
fn checked_kubeconfig_read_clears_transport_storage_in_every_mode() -> Result<()> {
    let path = format!("{ROOT}/clusters/{CLUSTER}/kubeconfig?redacted=true");
    let headers = [RequestHeader::accept(MediaType::JSON)];
    let expected = ExpectedRequest::new(Method::Get, ok(RequestTarget::new(&path)))
        .with_headers(ok(RequestHeaders::new(&headers)));
    let received = ResponseFixture::success(ok(FixtureBody::new(FILE.as_bytes())))
        .with_content_type("application/json");
    let exchanges = [MockExchange::new(expected, received)];
    let r = review::<GetClusterKubeConfig>().kubeconfig(false, false);
    let case = approved(&r);
    let request =
        GetClusterKubeConfig::request(CLUSTER)?.with(GetClusterKubeConfig::REDACTED, true)?;
    for mode in 0..3 {
        let client = case.client::<GetClusterKubeConfig>(&exchanges);
        let mut body = [1; 1024];
        let mut headers = [1; 1024];
        let response = ok(match mode {
            0 => client.read_blocking(&request, case.intent, WALL, &mut body, &mut headers),
            1 => send(client.read_async(&request, case.intent, WALL, &mut body, &mut headers)),
            _ => {
                ready(client.read_local_async(&request, case.intent, WALL, &mut body, &mut headers))
            }
        });
        assert!(client.transport.is_complete());
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        assert!(response.with_kubeconfig(&mut body, |v| v.ends_with("Config\n"))?);
        assert!(body.iter().all(|b| *b == 0));
    }
    Ok(())
}
