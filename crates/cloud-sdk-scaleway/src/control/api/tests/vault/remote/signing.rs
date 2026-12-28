use super::*;

#[test]
fn signing_payload_choice_and_algorithm_must_agree() -> Result<()> {
    let (mut bytes, mut representative, mut raw) = ([0; 32], [0; 64], [1, 2, 3]);
    let digest = SecretBuffer::new(&mut bytes);
    let mu = SecretBuffer::new(&mut representative);
    let message = SecretBuffer::new(&mut raw);
    let input = Call::Sign(Message::Digest(&digest));
    let choice = remote(Algorithm::EcP256, input);
    let request = Sign::request(KEY)?.with(Sign::DIGEST, digest.as_slice())?;
    for wrong in [Algorithm::Aes256Gcm, Algorithm::Dsa44, Algorithm::Kem1024] {
        review(&remote(wrong, input)).rejects(&request, ContractError::Intent);
    }
    review(&remote(Algorithm::EcP384, input)).rejects(&request, ContractError::Value);
    review(&choice).rejects(&Sign::request(KEY)?, ContractError::Combination);
    review(&choice).rejects(
        &Sign::request(KEY)?
            .with(Sign::DIGEST, digest.as_slice())?
            .with(Sign::MSG, message.as_slice())?,
        ContractError::Combination,
    );
    let reply = result(r#""signature":"BAUG""#);
    invalid(
        review(&choice),
        &request,
        &reply.replace("BAUG", ""),
        ContractError::Value,
    );
    invalid(
        review(&choice),
        &request,
        &reply.replace(KEY, OTHER),
        ContractError::Scope,
    );
    let out = review(&choice).exchange(
        request,
        Method::Post,
        &path("sign"),
        Some(&format!(r#"{{"digest":"{}="}}"#, "A".repeat(43))),
        &reply,
    );
    out.into_signature(rid(KEY))?
        .with_secret(|bytes| assert!(bytes == [4, 5, 6]));
    let raw = remote(Algorithm::Dsa65, Call::Sign(Message::Raw(&message)));
    let _ = review(&raw).exchange(
        Sign::request(KEY)?.with(Sign::MSG, message.as_slice())?,
        Method::Post,
        &path("sign"),
        Some(r#"{"msg":"AQID"}"#),
        &reply,
    );
    let external = remote(Algorithm::Dsa87, Call::Sign(Message::ExternalMu(&mu)));
    let input = Sign::request(KEY)?.with(Sign::EXTERNAL_MU, mu.as_slice())?;
    review(&raw).rejects(&input, ContractError::Intent);
    let _ = review(&external).exchange(
        input,
        Method::Post,
        &path("sign"),
        Some(&format!(r#"{{"external_mu":"{}=="}}"#, "A".repeat(86))),
        &reply,
    );
    Ok(())
}

#[test]
fn verification_must_be_explicit_and_false_is_not_success() -> Result<()> {
    let (mut sig, mut raw, mut bytes) = ([4, 5, 6], [1, 2, 3], [0; 48]);
    let signature = SecretBuffer::new(&mut sig);
    let message = SecretBuffer::new(&mut raw);
    let digest = SecretBuffer::new(&mut bytes);
    let effect = remote(
        Algorithm::Dsa44,
        Call::Verify(Message::Raw(&message), &signature),
    );
    let request =
        Verify::request(KEY, signature.as_slice())?.with(Verify::MSG, message.as_slice())?;
    let cx = review(&effect);
    cx.rejects(
        &Verify::request(KEY, &[4, 5, 6])?.with(Verify::MSG, message.as_slice())?,
        ContractError::Intent,
    );
    let bad = remote(
        Algorithm::Dsa44,
        Call::Verify(Message::ExternalMu(&message), &signature),
    );
    review(&bad).rejects(&request, ContractError::Intent);
    for invalid_result in [
        format!(r#"{{"key_id":"{KEY}"}}"#),
        result(r#""valid":null"#),
        result(r#""valid":"true""#),
    ] {
        invalid(cx, &request, &invalid_result, ContractError::Value);
    }
    invalid(
        cx,
        &request,
        &result(r#""valid":true"#).replace(KEY, OTHER),
        ContractError::Scope,
    );
    let response = cx.exchange(
        request,
        Method::Post,
        &path("verify"),
        Some(r#"{"msg":"AQID","signature":"BAUG"}"#),
        &result(r#""valid":false"#),
    );
    assert_eq!(response.into_verification(rid(KEY))?, Verification::Invalid);

    let signed = remote(
        Algorithm::EcP384,
        Call::Verify(Message::Digest(&digest), &signature),
    );
    let request =
        Verify::request(KEY, signature.as_slice())?.with(Verify::DIGEST, digest.as_slice())?;
    let response = review(&signed).exchange(
        request,
        Method::Post,
        &path("verify"),
        Some(&format!(
            r#"{{"digest":"{}","signature":"BAUG"}}"#,
            "A".repeat(64)
        )),
        &result(r#""valid":true"#),
    );
    assert_eq!(response.into_verification(rid(KEY))?, Verification::Valid);
    Ok(())
}
