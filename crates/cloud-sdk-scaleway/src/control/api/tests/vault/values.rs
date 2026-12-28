use super::*;
use m::*;
use secret::{
    Access, Address, Creation, Expiration, Expiry, OnAccess, Publish, Selector, Snapshot, Status,
    Version,
};

fn choice() -> Access {
    Access {
        address: Address::Id,
        selector: Selector::Exact(2),
        version: versions::latest(),
        effect: OnAccess::Retain,
        crc32: Some(7),
    }
}
fn reply() -> String {
    format!(
        r#"{{"secret_id":"{SECRET}","revision":2,"type":"opaque","data_crc32":7,"data":"AQID"}}"#
    )
}
fn access(a: Access) -> Action<'static> {
    Action::Access(secrets::current(), a)
}

#[test]
fn create_exact_next_revision_and_inherit_expiration() -> Result<()> {
    let mut bytes = [1, 2, 3];
    {
        let data = SecretBuffer::new(&mut bytes);
        let mut secret = secrets::current();
        secret.settings.policy = Some(Expiry {
            time: Some(Duration::new(1, 500_000_000)?),
            once: false,
            action: Expiration::Disable,
        });
        let publish = Publish {
            data: &data,
            previous: Some(versions::latest()),
            disable_previous: true,
            crc32: Some(7),
        };
        let effect = Action::Publish(secret, publish);
        let request = CreateSecretVersion::request(SECRET, data.as_slice(), true)?
            .with(CreateSecretVersion::DATA_CRC32, 7)?;
        let cx = review(&effect);
        for bad in [
            CreateSecretVersion::request(OTHER, data.as_slice(), true)?
                .with(CreateSecretVersion::DATA_CRC32, 7)?,
            CreateSecretVersion::request(SECRET, &[1, 2, 3], true)?
                .with(CreateSecretVersion::DATA_CRC32, 7)?,
            CreateSecretVersion::request(SECRET, data.as_slice(), false)?
                .with(CreateSecretVersion::DATA_CRC32, 7)?,
            CreateSecretVersion::request(SECRET, data.as_slice(), true)?,
        ] {
            cx.rejects(&bad, ContractError::Intent);
        }
        let stale = Version {
            latest: false,
            ..versions::latest()
        };
        review(&Action::Publish(
            secret,
            Publish {
                previous: Some(stale),
                ..publish
            },
        ))
        .rejects(&request, ContractError::Intent);
        let result=versions::reply().replace("revision\":2","revision\":3").replace("/versions/2","/versions/3")
            .replace(r#""latest":true"#,r#""latest":true,"created_at":"2025-06-15T16:00:00.500Z","ephemeral_properties":{"expires_at":"2025-06-15T16:00:02Z","expires_once_accessed":false,"action":"disable"}"#);
        for bad in [
            versions::reply(),
            result.replace("disable", "delete"),
            result.replace("00:02Z", "00:03Z"),
            result.replace("latest\":true", "latest\":false"),
        ] {
            invalid(cx, &request, &bad, ContractError::Scope);
        }
        let out = cx.exchange(
            request,
            Method::Post,
            &format!("{}/versions", secrets::base()),
            Some(r#"{"data":"AQID","disable_previous":true,"data_crc32":7}"#),
            &result,
        );
        assert_eq!(out.data()?.get(SecretVersion::REVISION)?.required()?, 3);
    }
    assert_eq!(bytes, [0; 3]);
    Ok(())
}

#[test]
fn access_binds_revision_type_and_checksum_before_disclosure() -> Result<()> {
    assert_eq!(AccessSecretVersion::RISK, Risk::BillableDestructive);
    let request = AccessSecretVersion::request(SECRET, "2")?;
    let effect = access(choice());
    let cx = review(&effect);
    read().rejects(&request, ContractError::Intent);
    for wrong in [
        reply().replace(SECRET, OTHER),
        reply().replace("revision\":2", "revision\":3"),
        reply().replace("opaque", "certificate"),
        reply().replace("crc32\":7", "crc32\":8"),
        reply().replace(r#""data_crc32":7,"#, ""),
    ] {
        invalid(cx, &request, &wrong, ContractError::Scope);
    }
    for wrong in [
        reply().replace("AQID", ""),
        reply().replace("AQID", "!"),
        reply().replace("opaque", "unknown_type"),
        reply().replace("data_crc32", "unexpected"),
    ] {
        invalid(cx, &request, &wrong, ContractError::Value);
    }
    invalid(
        cx,
        &request,
        &reply().replace("AQID", &"A".repeat(87_384)),
        ContractError::Limit,
    );
    let out = cx.exchange(
        request,
        Method::Get,
        &format!("{}/versions/2/access", secrets::base()),
        None,
        &reply(),
    );
    let data = out
        .data()?
        .get(AccessSecretVersionResponse::DATA)?
        .required()?;
    assert_eq!(format!("{data:?}"), "Observed([redacted])");
    let payload = out.into_secret(rid(SECRET), 2)?;
    assert_eq!(format!("{payload:?}"), "OneTimeSecret([redacted])");
    payload.deliver(|bytes| bytes.with_secret(|v| assert!(v == [1, 2, 3])));
    Ok(())
}

#[test]
fn access_by_path_keeps_the_expected_uuid_and_latest_resolution() -> Result<()> {
    assert_eq!(AccessSecretVersionByPath::RISK, Risk::BillableDestructive);
    let request = AccessSecretVersionByPath::request("latest_enabled", "/app", "sales", PROJECT)?;
    let approval = access(Access {
        address: Address::Path,
        selector: Selector::LatestEnabled(2),
        ..choice()
    });
    let cx = review(&approval);
    for wrong in [
        AccessSecretVersionByPath::request("latest", "/app", "sales", PROJECT)?,
        AccessSecretVersionByPath::request("latest_enabled", "/app", "other", PROJECT)?,
        AccessSecretVersionByPath::request("latest_enabled", "/other", "sales", PROJECT)?,
    ] {
        cx.rejects(&wrong, ContractError::Intent);
    }
    cx.rejects(
        &AccessSecretVersionByPath::request("latest_enabled", "/app", "sales", OTHER)?,
        ContractError::Scope,
    );
    invalid(
        cx,
        &request,
        &reply().replace(SECRET, OTHER),
        ContractError::Scope,
    );
    invalid(
        cx,
        &request,
        &reply().replace("revision\":2", "revision\":3"),
        ContractError::Scope,
    );
    let url = format!(
        "{}/secrets-by-path/versions/latest_enabled/access?secret_path=%2Fapp&secret_name=sales&project_id={PROJECT}",
        secrets::BASE
    );
    let out = cx.exchange(request, Method::Get, &url, None, &reply());
    assert!(matches!(
        out.into_secret(rid(SECRET), 3),
        Err(ContractError::Scope)
    ));
    Ok(())
}

#[test]
fn single_use_requires_exact_identity_and_acknowledgment() -> Result<()> {
    let v = versions::latest();
    let props = Expiry {
        time: Some(at(1_750_000_001)),
        once: true,
        action: Expiration::Delete,
    };
    let consumed = Version {
        properties: Some(props),
        ..v
    };
    let a = Access {
        version: consumed,
        effect: OnAccess::Delete,
        ..choice()
    };
    let exact = AccessSecretVersion::request(SECRET, "2")?;
    let mut ephemeral = secrets::current();
    ephemeral.settings.policy = Some(Expiry {
        time: None,
        once: true,
        action: Expiration::Delete,
    });
    review(&Action::Access(ephemeral, choice())).rejects(&exact, ContractError::Intent);
    for wrong in [
        Access {
            effect: OnAccess::Retain,
            ..a
        },
        Access {
            effect: OnAccess::Disable,
            ..a
        },
        Access {
            version: Version {
                status: Status::Disabled,
                ..consumed
            },
            ..a
        },
        Access {
            version: Version {
                properties: Some(Expiry {
                    time: Some(at(1_750_000_000)),
                    ..props
                }),
                ..v
            },
            ..a
        },
    ] {
        review(&access(wrong)).rejects(&exact, ContractError::Intent);
    }
    let alias = Access {
        selector: Selector::Latest(2),
        ..a
    };
    review(&access(alias)).rejects(
        &AccessSecretVersion::request(SECRET, "latest")?,
        ContractError::Intent,
    );
    let name = Access {
        address: Address::Path,
        ..a
    };
    review(&access(name)).rejects(
        &AccessSecretVersionByPath::request("2", "/app", "sales", PROJECT)?,
        ContractError::Intent,
    );
    let out = review(&access(a)).exchange(
        exact,
        Method::Get,
        &format!("{}/versions/2/access", secrets::base()),
        None,
        &reply(),
    );
    assert!(matches!(
        out.into_secret(rid(OTHER), 2),
        Err(ContractError::Scope)
    ));
    Ok(())
}

#[test]
fn first_version_payload_budget_and_no_implicit_disable() -> Result<()> {
    let settings = Creation {
        key: None,
        ..secrets::current().settings
    };
    let initial = Snapshot {
        versions: 0,
        settings,
        ..secrets::current()
    };
    for n in [0, 65_536, 65_537] {
        let mut bytes = alloc::vec![0x83;n];
        {
            let data = SecretBuffer::new(&mut bytes);
            let approval = Action::Publish(
                initial,
                Publish {
                    data: &data,
                    previous: None,
                    disable_previous: false,
                    crc32: None,
                },
            );
            let cx = review(&approval);
            let request = CreateSecretVersion::request(SECRET, data.as_slice(), false)?;
            match n {
                0 => cx.rejects(&request, ContractError::Value),
                65_536 => {
                    let client = cx.client::<CreateSecretVersion>(&[]);
                    let _ = client.prepare(&request, cx.intent)?;
                }
                _ => cx.rejects(&request, ContractError::Limit),
            }
        }
        assert!(bytes.iter().all(|v| *v == 0));
    }
    Ok(())
}
