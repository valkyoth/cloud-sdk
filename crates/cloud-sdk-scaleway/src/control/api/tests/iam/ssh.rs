use super::*;
use alloc::{string::String, vec::Vec};

// Synthetic wire fields only. No actual key derivation, loading or signing.
fn line(kind: &str, fields: &[&[u8]]) -> String {
    let mut blob = Vec::new();
    for field in core::iter::once(kind.as_bytes()).chain(fields.iter().copied()) {
        blob.extend(ok(u32::try_from(field.len())).to_be_bytes());
        blob.extend(field);
    }
    let mut out = [0; 1024];
    let len = ok(base64_ng::STANDARD.encode_slice(&blob, &mut out));
    let encoded = ok(core::str::from_utf8(out.get(..len).unwrap_or_default()));
    format!("{kind} {encoded} fixture")
}

fn scoped(cx: Case<'_>) -> Case<'_> {
    Case {
        account: project(),
        ..cx
    }
}

#[test]
fn register_observe_disable_and_remove() -> Result<()> {
    let pid = ok(ProjectId::new(PROJECT));
    let id = rid(OTHER);
    let raw = line("ssh-ed25519", &[&[7; 32]]);
    let key = SshPublicKey::parse(&raw)?;
    assert_eq!(key.algorithm(), SshAlgorithm::Ed25519);
    assert_eq!(format!("{key:?}"), "SshPublicKey([redacted])");
    let reply = format!(
        r#"{{"id":"{OTHER}","name":"ops","project_id":"{PROJECT}","organization_id":"{ORG}","public_key":"{raw}","disabled":true}}"#
    );
    let path = "/iam/v1alpha1/ssh-keys";
    let single = format!("{path}/{OTHER}");
    let _create = scoped(review(IamChange::CreateSshKey(pid, key))).exchange(
        key.registration("ops", pid)?,
        Method::Post,
        path,
        Some(&format!(
            r#"{{"name":"ops","public_key":"{raw}","project_id":"{PROJECT}"}}"#
        )),
        &reply,
    );
    let _get = scoped(read()).exchange(
        GetSSHKey::request(OTHER)?,
        Method::Get,
        &single,
        None,
        &reply,
    );
    let page = scoped(read()).exchange(
        ListSSHKeys::request()?
            .with(ListSSHKeys::PROJECT_ID, PROJECT)?
            .with(ListSSHKeys::DISABLED, true)?,
        Method::Get,
        &format!("{path}?project_id={PROJECT}&disabled=true"),
        None,
        &format!(r#"{{"ssh_keys":[{reply}],"total_count":1}}"#),
    );
    assert_eq!(page.page().and_then(Page::total), Some(1));
    let disable = scoped(review(IamChange::UpdateSshKey(pid, id, Some(true))));
    disable.rejects(
        &UpdateSSHKey::request(OTHER)?.with(UpdateSSHKey::DISABLED, false)?,
        ContractError::Intent,
    );
    let _edit = disable.exchange(
        UpdateSSHKey::request(OTHER)?.with(UpdateSSHKey::DISABLED, true)?,
        Method::Patch,
        &single,
        Some(r#"{"disabled":true}"#),
        &reply,
    );
    let _remove = scoped(review(IamChange::DeleteSshKey(pid, id))).exchange(
        DeleteSSHKey::request(OTHER)?,
        Method::Delete,
        &single,
        None,
        "",
    );
    Ok(())
}

#[test]
fn reject_substitution_scope_and_size() -> Result<()> {
    let pid = ok(ProjectId::new(PROJECT));
    let raw = line("ssh-ed25519", &[&[7; 32]]);
    let key = SshPublicKey::parse(&raw)?;
    let cx = scoped(review(IamChange::CreateSshKey(pid, key)));
    cx.rejects(
        &CreateSSHKey::request("ops", "not a key", PROJECT)?,
        ContractError::Intent,
    );
    cx.rejects(
        &key.registration(&"a".repeat(1001), pid)?,
        ContractError::Limit,
    );
    scoped(read()).rejects(
        &ListSSHKeys::request()?.with(ListSSHKeys::ORGANIZATION_ID, ORG)?,
        ContractError::Missing,
    );
    rejected_reply(
        scoped(read()),
        &GetSSHKey::request(OTHER)?,
        &format!(r#"{{"id":"{OTHER}","organization_id":"{ORG}","project_id":"{USER}"}}"#),
        ContractError::Scope,
    );
    Ok(())
}

#[test]
fn malformed_framing_algorithm_and_key_material() {
    let public = line("ssh-ed25519", &[&[7; 32]]);
    for bad in [
        "ssh-ed25519 !!!!".into(),
        "ssh-ed25519 /////w==".into(),
        "-----BEGIN PRIVATE KEY-----".into(),
        format!("from=elsewhere {public}"),
        format!("{public}\n{public}"),
        public.replacen("ssh-ed25519", "ssh-rsa", 1),
        line("ssh-ed25519", &[&[0; 32]]),
        line("ssh-ed25519", &[&[7; 31]]),
        line("ssh-ed25519", &[&[7; 32], b"tail"]),
        line("ssh-dss", &[&[1_u8][..]; 4]),
        line("ssh-rsa", &[&[2], &[7; 256]]),
        line("ssh-rsa", &[&[0, 1], &[7; 256]]),
        line("ssh-rsa", &[&[3], &[7; 255]]),
        line("ssh-rsa", &[&[3], &[255; 256]]),
        line("ecdsa-sha2-nistp256", &[b"nistp521", &[4; 65]]),
        line("ecdsa-sha2-nistp256", &[b"nistp256", &[2; 65]]),
        line("ssh-ed448", &[&[7; 57]]),
    ] {
        assert_eq!(SshPublicKey::parse(&bad).err(), Some(ContractError::Value));
    }
    assert_eq!(
        SshPublicKey::parse(&"x".repeat(65_001)).err(),
        Some(ContractError::Limit)
    );
}

#[test]
fn recognized_public_encodings() -> Result<()> {
    let modulus = [&[0][..], &[255; 256]].concat();
    for (wire, expected) in [
        (line("ssh-rsa", &[&[1, 0, 1], &modulus]), SshAlgorithm::Rsa),
        (
            line("ssh-dss", &[&[7; 128], &[7; 20], &[7; 128], &[7; 128]]),
            SshAlgorithm::Dss,
        ),
        (
            line("ecdsa-sha2-nistp256", &[b"nistp256", &[4; 65]]),
            SshAlgorithm::NistP256,
        ),
        (
            line("ecdsa-sha2-nistp384", &[b"nistp384", &[4; 97]]),
            SshAlgorithm::NistP384,
        ),
        (
            line("ecdsa-sha2-nistp521", &[b"nistp521", &[4; 133]]),
            SshAlgorithm::NistP521,
        ),
    ] {
        assert_eq!(SshPublicKey::parse(&wire)?.algorithm(), expected);
    }
    Ok(())
}
