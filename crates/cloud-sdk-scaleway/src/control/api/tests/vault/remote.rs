use super::*;
use crate::control::vault::remote::{Call, Message, Payload, Release, Verification};
use k::*;
use key::{Algorithm, Snapshot};

mod limits;
mod signing;

fn path(action: &str) -> String {
    format!("/key-manager/v1alpha1/regions/fr-par/keys/{KEY}/{action}")
}
fn result(fields: &str) -> String {
    format!(r#"{{"key_id":"{KEY}",{fields}}}"#)
}
fn remote<'a>(algorithm: Algorithm, call: Call<'a>) -> Action<'a> {
    Action::Remote(
        Snapshot {
            algorithm,
            ..keys::current()
        },
        call,
    )
}
fn check(output: crate::credentials::OneTimeSecret, expected: &[u8]) {
    assert_eq!(format!("{output:?}"), "OneTimeSecret([redacted])");
    output.deliver(|bytes| bytes.with_secret(|v| assert!(v == expected)));
}

#[test]
fn encrypt_is_bound_to_both_guarded_slices() -> Result<()> {
    let (mut text, mut aad) = ([0, 1, 2], [3, 4, 5]);
    {
        let data = SecretBuffer::new(&mut text);
        let associated = SecretBuffer::new(&mut aad);
        let payload = Payload {
            data: &data,
            associated: Some(&associated),
        };
        let call = Call::Encrypt(payload);
        let effect = remote(Algorithm::Aes256Gcm, call);
        let cx = review(&effect);
        let request = Encrypt::request(KEY, data.as_slice())?
            .with(Encrypt::ASSOCIATED_DATA, associated.as_slice())?;
        let out = result(r#""ciphertext":"BgcI""#);
        read().rejects(&request, ContractError::Intent);
        for bad in [
            remote(Algorithm::Oaep2048, call),
            remote(Algorithm::EcP256, call),
            remote(Algorithm::Aes256Gcm, Call::Decrypt(payload)),
            Action::Remote(
                Snapshot {
                    locked: true,
                    ..keys::current()
                },
                call,
            ),
            Action::Remote(
                Snapshot {
                    state: key::State::Disabled,
                    ..keys::current()
                },
                call,
            ),
            Action::Remote(
                Snapshot {
                    id: rid(OTHER),
                    ..keys::current()
                },
                call,
            ),
        ] {
            review(&bad).rejects(&request, ContractError::Intent);
        }
        for wrong in [
            Encrypt::request(KEY, &[0, 1, 2])?
                .with(Encrypt::ASSOCIATED_DATA, associated.as_slice())?,
            Encrypt::request(KEY, data.as_slice())?.with(Encrypt::ASSOCIATED_DATA, &[3, 4, 5])?,
            Encrypt::request(KEY, data.as_slice())?,
        ] {
            cx.rejects(&wrong, ContractError::Intent);
        }
        invalid(cx, &request, &out.replace(KEY, OTHER), ContractError::Scope);
        for bad in [
            out.replace("BgcI", ""),
            out.replace("BgcI", "***"),
            result(r#""ciphertext":"AA==","plaintext":"AA==""#),
        ] {
            invalid(cx, &request, &bad, ContractError::Value);
        }
        let response = cx.exchange(
            request,
            Method::Post,
            &path("encrypt"),
            Some(r#"{"plaintext":"AAEC","associated_data":"AwQF"}"#),
            &out,
        );
        response
            .into_ciphertext(rid(KEY))?
            .with_secret(|v| assert!(v == [6, 7, 8]));
    }
    assert_eq!(text, [0; 3]);
    assert_eq!(aad, [0; 3]);
    Ok(())
}

#[test]
fn decrypt_preserves_both_outputs_and_checks_context() -> Result<()> {
    let mut bytes = [6, 7, 8];
    let mut aad = [3, 4, 5];
    let data = SecretBuffer::new(&mut bytes);
    let context = SecretBuffer::new(&mut aad);
    let request = Decrypt::request(KEY, data.as_slice())?
        .with(Decrypt::ASSOCIATED_DATA, context.as_slice())?;
    let payload = Payload {
        data: &data,
        associated: Some(&context),
    };
    let choice = remote(Algorithm::Aes256Gcm, Call::Decrypt(payload));
    review(&choice).rejects(
        &Decrypt::request(KEY, data.as_slice())?.with(Decrypt::ASSOCIATED_DATA, &[1, 2])?,
        ContractError::Intent,
    );
    let response = result(r#""plaintext":"AAEC","ciphertext":"CQoL""#);
    invalid(
        review(&choice),
        &request,
        &response.replace("CQoL", ""),
        ContractError::Value,
    );
    let out = review(&choice).exchange(
        request,
        Method::Post,
        &path("decrypt"),
        Some(r#"{"ciphertext":"BgcI","associated_data":"AwQF"}"#),
        &response,
    );
    let both = out.into_decryption(rid(KEY))?;
    check(both.plaintext, &[0, 1, 2]);
    both.rotated_ciphertext
        .ok_or(ContractError::Missing)?
        .with_secret(|v| assert!(v == [9, 10, 11]));
    let choice = remote(
        Algorithm::Oaep4096,
        Call::Decrypt(Payload {
            data: &data,
            associated: None,
        }),
    );
    let out = review(&choice).exchange(
        Decrypt::request(KEY, data.as_slice())?,
        Method::Post,
        &path("decrypt"),
        Some(r#"{"ciphertext":"BgcI"}"#),
        &result(r#""plaintext":"AQ==""#),
    );
    assert!(matches!(
        out.into_decryption(rid(OTHER)),
        Err(ContractError::Scope)
    ));
    Ok(())
}

#[test]
fn generate_requires_an_explicit_release_policy() -> Result<()> {
    let opaque = remote(
        Algorithm::Aes256Gcm,
        Call::Generate(Release::CiphertextOnly),
    );
    let full = remote(Algorithm::Aes256Gcm, Call::Generate(Release::WithPlaintext));
    let request = GenerateDataKey::request(KEY, "aes_256_gcm", true)?;
    let fields = r#""algorithm":"aes_256_gcm","ciphertext":"AQID""#;
    let ciphertext = result(fields);
    let response = result(&format!(r#"{fields},"plaintext":"{}=""#, "A".repeat(43)));
    review(&full).rejects(&request, ContractError::Intent);
    review(&opaque).rejects(
        &GenerateDataKey::request(KEY, "unknown_symmetric_encryption", true)?,
        ContractError::Intent,
    );
    invalid(review(&opaque), &request, &response, ContractError::Value);
    invalid(
        review(&opaque),
        &request,
        &ciphertext.replace("aes_256_gcm", "other"),
        ContractError::Value,
    );
    let out = review(&opaque).exchange(
        request,
        Method::Post,
        &path("generate-data-key"),
        Some(r#"{"algorithm":"aes_256_gcm","without_plaintext":true}"#),
        &ciphertext,
    );
    let value = out.into_data_key(rid(KEY), Release::CiphertextOnly)?;
    assert!(value.plaintext.is_none());
    value.ciphertext.with_secret(|v| assert!(v == [1, 2, 3]));
    let request = GenerateDataKey::request(KEY, "aes_256_gcm", false)?;
    invalid(review(&full), &request, &ciphertext, ContractError::Value);
    invalid(
        review(&full),
        &request,
        &result(&format!(r#"{fields},"plaintext":"AA==""#)),
        ContractError::Value,
    );
    let out = review(&full).exchange(
        request,
        Method::Post,
        &path("generate-data-key"),
        Some(r#"{"algorithm":"aes_256_gcm","without_plaintext":false}"#),
        &response,
    );
    let value = out.into_data_key(rid(KEY), Release::WithPlaintext)?;
    check(value.plaintext.ok_or(ContractError::Missing)?, &[0; 32]);
    Ok(())
}

#[test]
fn encapsulation_uses_its_own_methods_and_exact_context() -> Result<()> {
    let (mut original, mut cipher, mut binding) = ([1, 2, 3], [4, 5, 6], [7, 8, 9]);
    let input = SecretBuffer::new(&mut original);
    let encrypted = SecretBuffer::new(&mut cipher);
    let associated = SecretBuffer::new(&mut binding);
    let wrap = Call::Wrap(Payload {
        data: &input,
        associated: Some(&associated),
    });
    let choice = remote(Algorithm::Kem768, wrap);
    let request = WrapKey::request(KEY, input.as_slice())?
        .with(WrapKey::ASSOCIATED_DATA, associated.as_slice())?;
    review(&remote(Algorithm::Aes256Gcm, wrap)).rejects(&request, ContractError::Intent);
    invalid(
        review(&choice),
        &request,
        &result(r#""ciphertext":"" "#),
        ContractError::Value,
    );
    let out = review(&choice).exchange(
        request,
        Method::Post,
        &path("wrap"),
        Some(r#"{"plaintext":"AQID","associated_data":"BwgJ"}"#),
        &result(r#""ciphertext":"BAUG""#),
    );
    out.into_ciphertext(rid(KEY))?
        .with_secret(|v| assert!(v == encrypted.as_slice()));
    let unwrap = Call::Unwrap(Payload {
        data: &encrypted,
        associated: Some(&associated),
    });
    let choice = remote(Algorithm::Kem768, unwrap);
    let request = UnwrapKey::request(KEY, encrypted.as_slice())?
        .with(UnwrapKey::ASSOCIATED_DATA, associated.as_slice())?;
    review(&choice).rejects(
        &UnwrapKey::request(KEY, encrypted.as_slice())?,
        ContractError::Intent,
    );
    invalid(
        review(&choice),
        &request,
        &result(r#""plaintext":"AQID""#).replace(KEY, OTHER),
        ContractError::Scope,
    );
    let out = review(&choice).exchange(
        request,
        Method::Post,
        &path("unwrap"),
        Some(r#"{"ciphertext":"BAUG","associated_data":"BwgJ"}"#),
        &result(r#""plaintext":"AQID""#),
    );
    check(out.into_unwrapped_key(rid(KEY))?, input.as_slice());
    Ok(())
}
