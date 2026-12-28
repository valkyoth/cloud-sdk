use super::*;
use reg::{
    DSRecordDigestInput as Digest, DSRecordInput as Ds, DSRecordPublicKeyInput as Key,
    EnableDomainDNSSEC as Enable,
};

const HEX: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
fn custom_ns() -> DnsEvidence<'static> {
    DnsEvidence::Domain {
        domain: NAME,
        external: false,
        scaleway_ns: false,
        dnssec_supported: true,
        dnssec_enabled: false,
        transfer_locked: false,
        auto_renew: false,
    }
}

fn signed(status: &str, ds: &str) -> String {
    domain().replace(
        r#""status":"active""#,
        &format!(r#""status":"active","dnssec":{{"status":"{status}","ds_records":[{ds}]}}"#),
    )
}

#[test]
fn managed_nameservers_generate_their_own_ds_and_disable_requires_coordination() -> Result<()> {
    let enable = || Enable::request(NAME);
    let _ = run(
        &review(&enable()?, DnsChange::EnableDnssec).evidence(registrar(DnsChange::EnableDnssec)),
        enable()?,
        Method::Post,
        &format!("domains/{NAME}/enable-dnssec"),
        Some("{}"),
        &signed("enabling", ""),
    );
    let disable = || reg::DisableDomainDNSSEC::request(NAME);
    let _ = run(
        &review(&disable()?, DnsChange::DisableDnssec)
            .evidence(registrar(DnsChange::DisableDnssec))
            .coordinate_ds(),
        disable()?,
        Method::Post,
        &format!("domains/{NAME}/disable-dnssec"),
        Some("{}"),
        &signed("disabled", ""),
    );
    Ok(())
}

#[test]
fn externally_managed_nameservers_require_exact_ds_and_checked_association() -> Result<()> {
    let digest = Digest::object()?
        .with(Digest::TYPE_, "sha_256")?
        .with(Digest::DIGEST, HEX)?;
    let ds = Ds::object()?
        .with(Ds::KEY_ID, 42)?
        .with(Ds::ALGORITHM, "ecdsap256sha256")?
        .with(Ds::DIGEST, &digest)?;
    let build = || Enable::request(NAME)?.with(Enable::DS_RECORD, &ds);
    let body = format!(
        r#"{{"key_id":42,"algorithm":"ecdsap256sha256","digest":{{"type":"sha_256","digest":"{HEX}"}}}}"#
    );
    let expected = build()?;
    let proof = review(&expected, DnsChange::EnableDnssec)
        .evidence(custom_ns())
        .coordinate_ds();
    let _ = run(
        &proof,
        build()?,
        Method::Post,
        &format!("domains/{NAME}/enable-dnssec"),
        Some(&format!(r#"{{"ds_record":{body}}}"#)),
        &signed("enabled", &body),
    );
    delivery::rejected(
        &expected,
        &proof,
        &signed("enabled", &body.replace("42,", "43,")),
    )?;
    approved(&proof.evidence(registrar(DnsChange::EnableDnssec)))
        .rejects(&expected, ContractError::Combination);
    let missing = Enable::request(NAME)?;
    approved(
        &review(&missing, DnsChange::EnableDnssec)
            .evidence(custom_ns())
            .coordinate_ds(),
    )
    .rejects(&missing, ContractError::Combination);
    Ok(())
}

#[test]
fn key_alternative_is_exclusive_and_never_derived_locally() -> Result<()> {
    let public = Key::object()?.with(Key::KEY, "a2tra2tra2tra2tra2tra2tra2tra2tra2tra2tra2s=")?;
    let key = Ds::object()?
        .with(Ds::KEY_ID, 42)?
        .with(Ds::ALGORITHM, "ed25519")?
        .with(Ds::PUBLIC_KEY, &public)?;
    let request = Enable::request(NAME)?.with(Enable::DS_RECORD, &key)?;
    let proof = review(&request, DnsChange::EnableDnssec)
        .evidence(custom_ns())
        .coordinate_ds();
    let client = approved(&proof).client::<Enable>(&[]);
    let prepared = client.prepare(&request, approved(&proof).intent)?;
    prepared.inspect(|_,_,body|assert_eq!(body,Some(r#"{"ds_record":{"key_id":42,"algorithm":"ed25519","public_key":{"key":"a2tra2tra2tra2tra2tra2tra2tra2tra2tra2tra2s="}}}"#.as_bytes())))?;
    let bad = Digest::object()?
        .with(Digest::TYPE_, "sha_384")?
        .with(Digest::DIGEST, "bad")?;
    for fields in [
        Ds::object()?
            .with(Ds::KEY_ID, 65_536)?
            .with(Ds::ALGORITHM, "ed25519")?
            .with(Ds::PUBLIC_KEY, &public)?,
        Ds::object()?
            .with(Ds::KEY_ID, 42)?
            .with(Ds::ALGORITHM, "ed25519")?
            .with(Ds::DIGEST, &bad)?,
        Ds::object()?
            .with(Ds::KEY_ID, 42)?
            .with(Ds::ALGORITHM, "rsamd5")?
            .with(Ds::PUBLIC_KEY, &public)?,
    ] {
        let req = Enable::request(NAME)?.with(Enable::DS_RECORD, &fields)?;
        approved(
            &review(&req, DnsChange::EnableDnssec)
                .evidence(custom_ns())
                .coordinate_ds(),
        )
        .rejects(&req, ContractError::Value);
    }
    let two = key.with(Ds::DIGEST, &bad)?;
    let req = Enable::request(NAME)?.with(Enable::DS_RECORD, &two)?;
    approved(
        &review(&req, DnsChange::EnableDnssec)
            .evidence(custom_ns())
            .coordinate_ds(),
    )
    .rejects(&req, ContractError::Combination);
    Ok(())
}
