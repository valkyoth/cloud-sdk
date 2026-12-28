use super::*;
use alloc::vec;

const ENTITY: &str = "urn:example:idp";
const SSO: &str = "https://idp.example.invalid/login";
const XML: &[u8] = br#"<md:EntityDescriptor xmlns:md="urn:oasis:names:tc:SAML:2.0:metadata" entityID="urn:example:idp"></md:EntityDescriptor>"#;

fn encoded(bytes: &[u8]) -> String {
    let mut buffer = vec![0; ok(base64_ng::STANDARD.encoded_len(bytes.len()))];
    let length = ok(base64_ng::STANDARD.encode_slice(bytes, &mut buffer));
    assert_eq!(length, buffer.len());
    ok(String::from_utf8(buffer))
}

fn framing() -> String {
    // Inert sequence envelope, no certificate or usable key material.
    let mut bytes = vec![0x30, 0x81, 0x80, 0x30];
    bytes.resize(131, 0);
    encoded(&bytes)
}

fn metadata(bytes: &[u8]) -> Case<'_> {
    let cx = review(IamSecurity::ParseMetadata(bytes));
    Case {
        intent: cx.intent.experimental(),
        ..cx
    }
}

#[test]
fn enable_review_update_and_remove() -> Result<()> {
    let path = format!("/iam/v1alpha1/organizations/{ORG}/saml");
    let single = format!("/iam/v1alpha1/saml/{APP}");
    let initial = format!(r#"{{"id":"{APP}","status":"missing_certificate"}}"#);
    let _enable = recovery(IamSecurity::EnableSaml).exchange(
        EnableOrganizationSaml::request(ORG)?,
        Method::Post,
        &path,
        Some("{}"),
        &initial,
    );
    let _get = read().exchange(
        GetOrganizationSaml::request(ORG)?,
        Method::Get,
        &path,
        None,
        &initial,
    );
    let pair = format!(r#""entity_id":"{ENTITY}","single_sign_on_url":"{SSO}""#);
    let cx = recovery(IamSecurity::UpdateSaml(rid(APP), Some(ENTITY), Some(SSO)));
    let _update = cx.exchange(
        UpdateSaml::request(APP)?
            .with(UpdateSaml::ENTITY_ID, ENTITY)?
            .with(UpdateSaml::SINGLE_SIGN_ON_URL, SSO)?,
        Method::Patch,
        &single,
        Some(&format!("{{{pair}}}")),
        &format!(r#"{{"id":"{APP}",{pair}}}"#),
    );
    let _delete = recovery(IamSecurity::DeleteSaml(rid(APP))).exchange(
        DeleteSaml::request(APP)?,
        Method::Delete,
        &single,
        None,
        "",
    );
    Ok(())
}

#[test]
fn add_list_get_and_remove_certificate() -> Result<()> {
    let path = format!("/iam/v1alpha1/saml/{APP}/certificates");
    let single = format!("/iam/v1alpha1/saml-certificates/{OTHER}");
    let public = framing();
    let pem = format!("-----BEGIN CERTIFICATE-----\n{public}\n-----END CERTIFICATE-----");
    let cert = format!(r#"{{"id":"{OTHER}","type":"signing","content":"{public}"}}"#);
    let _add = recovery(IamSecurity::AddCertificate(rid(APP),"signing",&pem)).exchange(
        AddSamlCertificate::request(APP,"signing",&pem)?,Method::Post,&path,
        Some(&format!(r#"{{"type":"signing","content":"-----BEGIN CERTIFICATE-----\n{public}\n-----END CERTIFICATE-----"}}"#)),&cert);
    let _list = read().exchange(
        ListSamlCertificates::request(APP)?,
        Method::Get,
        &path,
        None,
        &format!(r#"{{"certificates":[{cert}]}}"#),
    );
    let _get = read().exchange(
        GetSamlCertificate::request(OTHER)?,
        Method::Get,
        &single,
        None,
        &cert,
    );
    let _delete = recovery(IamSecurity::DeleteCertificate(rid(OTHER))).exchange(
        DeleteSamlCertificate::request(OTHER)?,
        Method::Delete,
        &single,
        None,
        "",
    );
    Ok(())
}

#[test]
fn experimental_metadata_is_only_an_observation() -> Result<()> {
    let file = InputScwFile::object("metadata.xml", "application/xml", XML)?;
    let request = ParseSamlMetadata::request(&file)?;
    review(IamSecurity::ParseMetadata(XML)).rejects(&request, ContractError::Intent);
    metadata(b"different").rejects(&request, ContractError::Intent);
    let result = metadata(XML).exchange(request,Method::Post,"/iam/v1alpha1/parse-saml-metadata",
        Some(&format!(r#"{{"file":{{"name":"metadata.xml","content_type":"application/xml","content":"{}"}}}}"#,encoded(XML))),
        &format!(r#"{{"entity_id":"{ENTITY}","single_sign_on_url":"{SSO}","signing_certificates":["{}"]}}"#,framing()));
    assert_eq!(
        result
            .data()?
            .get(ParseSamlMetadataResponse::SIGNING_CERTIFICATES)?
            .required()?
            .len(),
        1
    );
    Ok(())
}

#[test]
fn malformed_metadata_and_untrusted_locations() -> Result<()> {
    for (name, mime, contents) in [
        ("../file.xml", "application/xml", XML),
        ("file.xml", "text/html", XML),
        (
            "file.xml",
            "application/xml",
            b"<!DOCTYPE x><EntityDescriptor/>",
        ),
        ("file.xml", "application/xml", b"<html></html>"),
        ("file.xml", "application/xml", b"\x00\xff"),
        (
            "file.xml",
            "application/xml",
            b"<EntityDescriptor xmlns=\"urn:oasis:names:tc:SAML:2.0:metadata\"></wrong>",
        ),
    ] {
        let file = InputScwFile::object(name, mime, contents)?;
        metadata(contents).rejects(&ParseSamlMetadata::request(&file)?, ContractError::Value);
    }
    let large = vec![b'X'; 262_145];
    let file = InputScwFile::object("metadata.xml", "application/xml", &large)?;
    metadata(&large).rejects(&ParseSamlMetadata::request(&file)?, ContractError::Limit);
    for url in [
        "http://idp.example.invalid/",
        "https://user@idp.example.invalid/",
        "https://idp.example.invalid/#fragment",
    ] {
        recovery(IamSecurity::UpdateSaml(rid(APP), None, Some(url))).rejects(
            &UpdateSaml::request(APP)?.with(UpdateSaml::SINGLE_SIGN_ON_URL, url)?,
            ContractError::Value,
        );
    }
    let file = InputScwFile::object("metadata.xml", "text/xml", XML)?;
    rejected_reply(
        metadata(XML),
        &ParseSamlMetadata::request(&file)?,
        r#"{"entity_id":"urn:example:idp","single_sign_on_url":"http://idp.example.invalid/","signing_certificates":[]}"#,
        ContractError::Value,
    );
    Ok(())
}

#[test]
fn require_reviewed_certificate_and_recovery() -> Result<()> {
    let public = framing();
    let record = AddSamlCertificate::request(APP, "signing", &public)?;
    let approve = IamSecurity::AddCertificate(rid(APP), "signing", &public);
    review(approve).rejects(&record, ContractError::Intent);
    recovery(IamSecurity::AddCertificate(rid(APP), "encryption", &public))
        .rejects(&record, ContractError::Intent);
    for text in [
        "-----BEGIN PRIVATE KEY-----",
        "!",
        "MAMCAQA=",
        "-----BEGIN CERTIFICATE-----\nbad",
    ] {
        recovery(IamSecurity::AddCertificate(rid(APP), "signing", text)).rejects(
            &AddSamlCertificate::request(APP, "signing", text)?,
            ContractError::Value,
        );
    }
    let too_large = "a".repeat(32_769);
    recovery(IamSecurity::AddCertificate(rid(APP), "signing", &too_large)).rejects(
        &AddSamlCertificate::request(APP, "signing", &too_large)?,
        ContractError::Limit,
    );
    let wrong = public.replace("AAAA", "BBBB");
    rejected_reply(
        recovery(approve),
        &record,
        &format!(r#"{{"id":"{OTHER}","type":"signing","content":"{wrong}"}}"#),
        ContractError::Scope,
    );
    Ok(())
}
