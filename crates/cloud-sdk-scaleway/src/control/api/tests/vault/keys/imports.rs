use super::*;
use key::{Import, ImportPlan, Wrapping};

fn external() -> Snapshot<'static> {
    Snapshot {
        origin: Origin::External,
        state: State::Pending,
        ..current()
    }
}
fn plan() -> ImportPlan<'static> {
    ImportPlan {
        project: ok(ProjectId::new(PROJECT)),
        region: Region::FrPar,
        key: rid(KEY),
        rotations: 2,
        wrapping: Wrapping::Oaep2048,
    }
}

#[test]
fn public_key_has_only_one_inert_envelope() -> Result<()> {
    let get = GetPublicKey::request(KEY)?;
    review(&Action::Key(current(), Change::PublicKey)).rejects(&get, ContractError::Intent);
    let key = Snapshot {
        algorithm: Algorithm::Oaep3072,
        ..current()
    };
    let action = Action::Key(key, Change::PublicKey);
    let out = r#"{"pem":"-----BEGIN PUBLIC KEY-----\nAQID\n-----END PUBLIC KEY-----\n"}"#;
    for bad in [
        out.replace("PUBLIC", "PRIVATE"),
        out.replace("AQID", "?"),
        out.replace("AQID", ""),
    ] {
        invalid(review(&action), &get, &bad, ContractError::Value);
    }
    let _ = review(&action).exchange(
        get,
        Method::Get,
        &format!("{}/public-key", base()),
        None,
        out,
    );
    Ok(())
}

fn parameters() -> Result<ControlResponse<GenerateKeyMaterialImportParameters>> {
    let request = GenerateKeyMaterialImportParameters::request(KEY, "rsa_oaep_2048_sha256")?;
    let approve = Action::Key(external(), Change::Parameters(plan()));
    review(&Action::Key(current(), Change::Parameters(plan())))
        .rejects(&request, ContractError::Intent);
    review(&Action::Key(
        external(),
        Change::Parameters(ImportPlan {
            wrapping: Wrapping::Oaep4096,
            ..plan()
        }),
    ))
    .rejects(&request, ContractError::Intent);
    let out = format!(r#"{{"key_id":"{KEY}","public_key":"AQID","import_token":"BAUG"}}"#);
    invalid(
        review(&approve),
        &request,
        &out.replace(KEY, OTHER),
        ContractError::Scope,
    );
    invalid(
        review(&approve),
        &request,
        &out.replace("BAUG", ""),
        ContractError::Value,
    );
    Ok(review(&approve).exchange(
        request,
        Method::Post,
        &format!("{}/import-parameters", base()),
        Some(r#"{"wrapping_algorithm":"rsa_oaep_2048_sha256"}"#),
        &out,
    ))
}

#[test]
fn wrapped_import_and_indexed_removal() -> Result<()> {
    let (mut public, mut token, mut material, mut salt) = ([99; 8], [99; 8], [0; 256], [7, 8, 9]);
    {
        let parameters = parameters()?.into_import_token(plan(), &mut public, &mut token)?;
        parameters.with_public_key(|alg, bytes| {
            assert_eq!(alg.name(), "rsa_oaep_2048_sha256");
            assert_eq!(bytes, &[1, 2, 3]);
        })?;
        let salt = SecretBuffer::new(&mut salt);
        let wrapped = SecretBuffer::new(&mut material);
        let input = Import {
            token: &parameters,
            wrapped: &wrapped,
            salt: Some(&salt),
        };
        let body = input.record()?;
        let request = ImportKeyMaterial::request(KEY)?
            .with(ImportKeyMaterial::SALT, salt.as_slice())?
            .with(ImportKeyMaterial::ENCRYPTED_KEY_MATERIAL, &body)?;
        let approve = Action::Key(external(), Change::Import(input));
        let raw = ImportKeyMaterial::request(KEY)?
            .with(ImportKeyMaterial::KEY_MATERIAL, wrapped.as_slice())?;
        review(&approve).rejects(&raw, ContractError::Value);
        let unguarded = ImportKeyMaterial::request(KEY)?
            .with(ImportKeyMaterial::SALT, &[7, 8, 9])?
            .with(ImportKeyMaterial::ENCRYPTED_KEY_MATERIAL, &body)?;
        review(&approve).rejects(&unguarded, ContractError::Intent);
        let stale = Snapshot {
            rotations: 3,
            ..external()
        };
        review(&Action::Key(stale, Change::Import(input))).rejects(&request, ContractError::Intent);
        let expected = format!(
            r#"{{"salt":"BwgJ","encrypted_key_material":{{"data":"{}==","import_token":"BAUG"}}}}"#,
            "A".repeat(342)
        );
        let _ = review(&approve).exchange(
            request,
            Method::Post,
            &format!("{}/import-key-material", base()),
            Some(&expected),
            &reply().replace("scaleway_kms", "external"),
        );
    }
    assert_eq!(public, [0; 8]);
    assert_eq!(token, [0; 8]);
    assert_eq!(salt, [0; 3]);
    let key = Snapshot {
        origin: Origin::External,
        ..current()
    };
    let delete = DeleteKeyMaterial::request(KEY, 1)?;
    for wrong in [
        current(),
        external(),
        Snapshot {
            rotations: 0,
            ..key
        },
        Snapshot {
            protected: true,
            ..key
        },
    ] {
        review(&Action::Key(wrong, Change::DeleteMaterial(1)))
            .rejects(&delete, ContractError::Intent);
    }
    review(&Action::Key(key, Change::DeleteMaterial(0))).rejects(&delete, ContractError::Intent);
    let _ = review(&Action::Key(key, Change::DeleteMaterial(1))).exchange(
        delete,
        Method::Post,
        &format!("{}/delete-key-material", base()),
        Some(r#"{"key_rotation_index":1}"#),
        "",
    );
    Ok(())
}

#[test]
fn failed_parameter_handoff_erases_both_buffers() -> Result<()> {
    let (mut public, mut token) = ([99; 8], [99; 2]);
    assert!(matches!(
        parameters()?.into_import_token(plan(), &mut public, &mut token),
        Err(ContractError::Limit)
    ));
    assert_eq!(public, [0; 8]);
    assert_eq!(token, [0; 2]);
    Ok(())
}
