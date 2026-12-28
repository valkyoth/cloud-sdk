use super::*;

// One byte per envelope. Neither a real certificate nor a usable key.
pub(super) const CHAIN: &str = concat!(
    "-----BEGIN CERTIFICATE-----\nAA==\n-----END CERTIFICATE-----\n",
    "-----BEGIN PRIVATE KEY-----\nAQ==\n-----END PRIVATE KEY-----\n"
);

#[test]
fn managed_and_imported_certificate_metadata_only() -> Result<()> {
    let automatic = CreateCertificateRequestLetsencryptConfig::object("example.test")?.with(
        CreateCertificateRequestLetsencryptConfig::SUBJECT_ALTERNATIVE_NAME,
        &["www.example.test"],
    )?;
    let path = format!("lbs/{LB}/certificates");
    write(
        LbChange::Issue,
        || CreateCertificate::request(LB, "site")?.with(CreateCertificate::LETSENCRYPT, &automatic),
        Method::Post,
        &path,
        Some(
            r#"{"name":"site","letsencrypt":{"common_name":"example.test","subject_alternative_name":["www.example.test"]}}"#,
        ),
        &certificate(),
    )?;
    let custom = CreateCertificateRequestCustomCertificate::object(CHAIN)?;
    write(
        LbChange::Import,
        || {
            CreateCertificate::request(LB, "site")?
                .with(CreateCertificate::CUSTOM_CERTIFICATE, &custom)
        },
        Method::Post,
        &path,
        Some(
            r#"{"name":"site","custom_certificate":{"certificate_chain":"-----BEGIN CERTIFICATE-----\nAA==\n-----END CERTIFICATE-----\n-----BEGIN PRIVATE KEY-----\nAQ==\n-----END PRIVATE KEY-----\n"}}"#,
        ),
        &certificate().replace("letsencrypt", "custom"),
    )?;
    write(
        LbChange::Configure,
        || UpdateCertificate::request(CERT, "site"),
        Method::Put,
        &format!("certificates/{CERT}"),
        Some(r#"{"name":"site"}"#),
        &certificate(),
    )?;
    write(
        LbChange::Remove,
        || DeleteCertificate::request(CERT),
        Method::Delete,
        &format!("certificates/{CERT}"),
        None,
        "",
    )
}

#[test]
fn subscribers_and_alert_relationship() -> Result<()> {
    let mail = SubscriberEmailConfigInput::object()?
        .with(SubscriberEmailConfigInput::EMAIL, "ops@example.test")?;
    let hook = SubscriberWebhookConfigInput::object()?.with(
        SubscriberWebhookConfigInput::URI,
        "https://notify.example.test/hook",
    )?;
    write(
        LbChange::Notify,
        || {
            CreateSubscriber::request("alerts")?
                .with(CreateSubscriber::EMAIL_CONFIG, &mail)?
                .with(CreateSubscriber::PROJECT_ID, PROJECT)
        },
        Method::Post,
        "subscribers",
        Some(&format!(
            r#"{{"name":"alerts","email_config":{{"email":"ops@example.test"}},"project_id":"{PROJECT}"}}"#
        )),
        &format!(
            r#"{{"id":"{SUB}","name":"alerts","email_config":{{"email":"ops@example.test"}}}}"#
        ),
    )?;
    write(
        LbChange::Notify,
        || UpdateSubscriber::request(SUB, "alerts")?.with(UpdateSubscriber::WEBHOOK_CONFIG, &hook),
        Method::Put,
        &format!("subscribers/{SUB}"),
        Some(r#"{"name":"alerts","webhook_config":{"uri":"https://notify.example.test/hook"}}"#),
        &subscriber(),
    )?;
    write(
        LbChange::Notify,
        || SubscribeToLb::request(LB, SUB),
        Method::Post,
        &format!("lb/{LB}/subscribe"),
        Some(&format!(r#"{{"subscriber_id":"{SUB}"}}"#)),
        &lb().replace(
            r#""status""#,
            &format!(r#""subscriber":{},"status""#, subscriber()),
        ),
    )?;
    write(
        LbChange::Remove,
        || UnsubscribeFromLb::request(LB),
        Method::Delete,
        &format!("lb/{LB}/unsubscribe"),
        None,
        &lb(),
    )?;
    write(
        LbChange::Remove,
        || DeleteSubscriber::request(SUB),
        Method::Delete,
        &format!("lb/subscription/{SUB}"),
        None,
        "",
    )
}

#[test]
fn no_ambiguous_or_malformed_key_material() -> Result<()> {
    for chain in [
        CHAIN.replace("AQ==", "?Q=="),
        CHAIN.replace("AA==", ""),
        CHAIN.replace("-----END PRIVATE KEY-----", "-----END RSA PRIVATE KEY-----"),
        CHAIN.replace("AQ==", "AQ==\nAQ=="),
        CHAIN.replace("AA==", "AQ==\rjunk"),
        format!("not a pem\n{CHAIN}"),
    ] {
        let custom = CreateCertificateRequestCustomCertificate::object(&chain)?;
        refused(
            CreateCertificate::request(LB, "site")?
                .with(CreateCertificate::CUSTOM_CERTIFICATE, &custom)?,
            LbChange::Import,
            ContractError::Value,
        );
    }
    for (chain, reason) in [
        ("x".repeat(262_145), ContractError::Limit),
        (CHAIN.repeat(2), ContractError::Duplicate),
        (
            String::from("-----BEGIN CERTIFICATE-----\nAA==\n-----END CERTIFICATE-----\n"),
            ContractError::Missing,
        ),
    ] {
        let custom = CreateCertificateRequestCustomCertificate::object(&chain)?;
        refused(
            CreateCertificate::request(LB, "site")?
                .with(CreateCertificate::CUSTOM_CERTIFICATE, &custom)?,
            LbChange::Import,
            reason,
        );
    }
    let input = CreateCertificateRequestCustomCertificate::object(CHAIN)?;
    let automatic = CreateCertificateRequestLetsencryptConfig::object("example.test")?;
    refused(
        CreateCertificate::request(LB, "site")?
            .with(CreateCertificate::CUSTOM_CERTIFICATE, &input)?
            .with(CreateCertificate::LETSENCRYPT, &automatic)?,
        LbChange::Import,
        ContractError::Combination,
    );
    refused(
        CreateCertificate::request(LB, "site")?,
        LbChange::Issue,
        ContractError::Combination,
    );
    let req = CreateCertificate::request(LB, "site")?
        .with(CreateCertificate::CUSTOM_CERTIFICATE, &input)?;
    assert_eq!(format!("{req:?}"), "Record([redacted])");
    approved(review(&req, LbChange::Issue)).rejects(&req, ContractError::Intent);
    let copy = String::from(CHAIN);
    let other = CreateCertificateRequestCustomCertificate::object(&copy)?;
    approved(review(&req, LbChange::Import)).rejects(
        &CreateCertificate::request(LB, "site")?
            .with(CreateCertificate::CUSTOM_CERTIFICATE, &other)?,
        ContractError::Intent,
    );
    Ok(())
}

#[test]
fn subscriber_destinations_require_one_valid_configuration() -> Result<()> {
    for uri in [
        "http://notify.example.test/",
        "https://example.test@other.test/",
        "https://example.test/%0A",
        "https://localhost/a",
        "https://[::1]/",
        "https://192.0.2.1/",
        "https://example.test/ok#fragment",
    ] {
        let dest =
            SubscriberWebhookConfigInput::object()?.with(SubscriberWebhookConfigInput::URI, uri)?;
        refused(
            UpdateSubscriber::request(SUB, "alerts")?
                .with(UpdateSubscriber::WEBHOOK_CONFIG, &dest)?,
            LbChange::Notify,
            ContractError::Value,
        );
    }
    let bad = SubscriberEmailConfigInput::object()?
        .with(SubscriberEmailConfigInput::EMAIL, "ops@example.test\r\nX")?;
    refused(
        UpdateSubscriber::request(SUB, "alerts")?.with(UpdateSubscriber::EMAIL_CONFIG, &bad)?,
        LbChange::Notify,
        ContractError::Value,
    );
    refused(
        UpdateSubscriber::request(SUB, "alerts")?,
        LbChange::Notify,
        ContractError::Combination,
    );
    Ok(())
}
