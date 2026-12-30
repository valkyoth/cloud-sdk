use super::*;

#[test]
fn replacing_or_reusing_the_wrong_approval_never_inherits_privilege() -> Result<()> {
    let req = SetPrivilege::request(DB, "shop", "alice", "readonly")?;
    let proof = review(&req, RdbChange::Grant).privileges();
    for intent in [
        Intent::default().review_rdb(&proof),
        Intent::default()
            .sensitive()
            .review_rdb(&proof)
            .accept_contract(),
        Intent::default()
            .sensitive()
            .review_rdb(&proof)
            .review_rdb(&RdbReview::default()),
    ] {
        Case {
            intent,
            ..regional()
        }
        .rejects(&req, ContractError::Intent);
    }
    for evidence in [
        RdbReview::new(org(), Region::FrPar, RdbChange::Grant, &req).privileges(),
        RdbReview::new(project(), Region::NlAms, RdbChange::Grant, &req).privileges(),
        review(&req, RdbChange::Revoke).privileges(),
        review(&req, RdbChange::Grant),
    ] {
        approved(&evidence).rejects(&req, ContractError::Intent);
    }
    let cx = approved(&proof);
    for pending in [
        SetPrivilege::request(OTHER, "shop", "alice", "readonly")?,
        SetPrivilege::request(DB, "shop", "alice", "all")?,
        SetPrivilege::request(DB, "shop", "bob", "readonly")?,
    ] {
        cx.rejects(&pending, ContractError::Intent);
    }
    let updated = UpdateUser::request(DB, "alice")?.with(UpdateUser::IS_ADMIN, true)?;
    cx.rejects(&updated, ContractError::Intent);
    Ok(())
}

#[test]
fn password_storage_is_borrowed_redacted_and_cleared_even_after_failure() -> Result<()> {
    use cloud_sdk_sanitization::SecretBuffer;
    let mut secret = sample_password(9).into_bytes();
    let mut copy = secret.clone();
    {
        let guarded = SecretBuffer::new(&mut secret);
        let other = SecretBuffer::new(&mut copy);
        let original = ok(core::str::from_utf8(guarded.as_slice()));
        let alternate = ok(core::str::from_utf8(other.as_slice()));
        assert!(original == alternate);
        assert!(!core::ptr::eq(original, alternate));
        let req = CreateUser::request(DB, "alice", original, false)?;
        assert_eq!(format!("{req:?}"), "Record([redacted])");
        let proof = review(&req, RdbChange::Credentials);
        approved(&proof).rejects(
            &CreateUser::request(DB, "alice", alternate, false)?,
            ContractError::Intent,
        );
        delivery::rejected_redacting(
            &req,
            &proof,
            &format!(r#"{{"name":"alice","is_admin":false,"password":"{original}"}}"#),
            original,
        )?;
    }
    assert!(secret.iter().chain(&copy).all(|b| *b == 0));
    Ok(())
}

#[test]
fn generated_passwords_exercise_the_exact_class_and_length_policy() -> Result<()> {
    for len in [8, 128] {
        let text = sample_password(len);
        let create = CreateUser::request(DB, "alice", &text, false)?;
        let proof = review(&create, RdbChange::Credentials);
        let case = approved(&proof);
        let client = case.client::<CreateUser>(&[]);
        let _prepared = client.prepare(&create, case.intent)?;
        assert!(client.transport.is_complete());
    }

    let password = sample_password(9);
    // Replace every occurrence, including any in the random suffix, without shortening the input.
    let invalid = [
        sample_password(8).replace(|c: char| c.is_ascii_punctuation(), "a"),
        password.to_ascii_uppercase(),
        password.to_ascii_lowercase(),
        password.replace(|c: char| c.is_ascii_digit(), "a"),
        sample_password(4),
        sample_password(7),
        format!("{}\n{}", sample_password(6), sample_password(1)),
    ];
    for text in invalid {
        let create = CreateUser::request(DB, "alice", &text, false)?;
        approved(&review(&create, RdbChange::Credentials)).rejects(&create, ContractError::Value);
    }
    let long = sample_password(129);
    let req = UpdateUser::request(DB, "alice")?.with(UpdateUser::PASSWORD, &long)?;
    approved(&review(&req, RdbChange::Credentials).evidence(alice(false, true)))
        .rejects(&req, ContractError::Value);
    Ok(())
}

#[test]
fn deletion_and_admin_reviews_do_not_cross_the_last_administrator_or_a_hold() -> Result<()> {
    let password = sample_password(9);
    let grant = CreateUser::request(DB, "alice", &password, true)?;
    approved(&review(&grant, RdbChange::Grant)).rejects(&grant, ContractError::Intent);
    approved(&review(&grant, RdbChange::Credentials).privileges())
        .rejects(&grant, ContractError::Intent);
    let demote = UpdateUser::request(DB, "alice")?.with(UpdateUser::IS_ADMIN, false)?;
    approved(
        &review(&demote, RdbChange::Revoke)
            .privileges()
            .evidence(alice(true, false)),
    )
    .rejects(&demote, ContractError::Intent);
    let delete = DeleteUser::request(DB, "alice")?;
    approved(
        &review(&delete, RdbChange::Revoke)
            .privileges()
            .evidence(alice(true, false)),
    )
    .rejects(&delete, ContractError::Intent);
    let target = DeleteDatabase::request(DB, "shop")?;
    let evidence = |managed| RdbEvidence::Database {
        instance: id(DB),
        name: "shop",
        managed,
    };
    let checked = review(&target, RdbChange::Delete);
    approved(&checked.evidence(evidence(true)).retention(time(END), None))
        .rejects(&target, ContractError::Intent);
    approved(
        &checked
            .evidence(evidence(false))
            .retention(time(END), Some(time(EXPIRES))),
    )
    .rejects(&target, ContractError::Intent);
    let remove = DeleteInstance::request(DB)?;
    approved(
        &review(&remove, RdbChange::Delete)
            .interruption()
            .network_change(),
    )
    .rejects(&remove, ContractError::Intent);
    Ok(())
}

#[test]
fn restore_binding_and_expiry_policy_include_existing_holds() -> Result<()> {
    for request in [
        RestoreDatabaseBackup::request(BACKUP, DB)?
            .with(RestoreDatabaseBackup::DATABASE_NAME, "staging")?,
        RestoreDatabaseBackup::request(BACKUP, OTHER)?,
        RestoreDatabaseBackup::request(SNAPSHOT, OTHER)?
            .with(RestoreDatabaseBackup::DATABASE_NAME, "staging")?,
    ] {
        let proof = review(&request, RdbChange::Restore)
            .evidence(restore())
            .retention(time(END), None)
            .privileges()
            .interruption();
        approved(&proof).rejects(&request, ContractError::Scope);
    }
    let req = RestoreDatabaseBackup::request(BACKUP, OTHER)?
        .with(RestoreDatabaseBackup::DATABASE_NAME, "staging")?;
    let proof = review(&req, RdbChange::Restore)
        .evidence(restore())
        .interruption();
    approved(&proof.retention(time(END), None)).rejects(&req, ContractError::Intent);
    approved(&proof.privileges().retention(time(END), Some(time(EXPIRES))))
        .rejects(&req, ContractError::Intent);
    let req = UpdateDatabaseBackup::request(BACKUP)?.with(UpdateDatabaseBackup::EXPIRES_AT, END)?;
    let checked = review(&req, RdbChange::Configure).evidence(origin());
    approved(&checked.retention(time(START), Some(time(EXPIRES))))
        .rejects(&req, ContractError::Intent);
    approved(&checked.retention(time(END), None)).rejects(&req, ContractError::Value);
    let proof = checked.retention(time(START), None);
    Case {
        intent: Intent::default().review_rdb(&proof),
        ..regional()
    }
    .rejects(&req, ContractError::Intent);
    let req = UpdateSnapshot::request(SNAPSHOT)?.with_null(UpdateSnapshot::EXPIRES_AT)?;
    approved(
        &review(&req, RdbChange::Configure).evidence(RdbEvidence::Snapshot(id(SNAPSHOT), id(DB))),
    )
    .rejects(&req, ContractError::Value);
    Ok(())
}

#[test]
fn acl_union_is_checked_per_family_for_append_and_replace_only() -> Result<()> {
    for ranges in [
        ["192.0.0.0/2", "0.0.0.0/1", "128.0.0.0/2"],
        ["8000::/1", "4000::/2", "::/2"],
    ] {
        let [a, b, c] = ranges;
        let first = ACLRuleRequest::object()?.with(ACLRuleRequest::IP, a)?;
        let second = ACLRuleRequest::object()?.with(ACLRuleRequest::IP, b)?;
        let third = ACLRuleRequest::object()?.with(ACLRuleRequest::IP, c)?;
        let items = [&first, &second, &third];
        let add = AddInstanceACLRules::request(DB, &items)?;
        let append = review(&add, RdbChange::Append).network_change();
        approved(&append).rejects(&add, ContractError::Intent);
        let proof = append.all_sources();
        let case = approved(&proof);
        let _ = case
            .client::<AddInstanceACLRules>(&[])
            .prepare(&add, case.intent)?;
        let set = SetInstanceACLRules::request(DB, &items)?;
        approved(&review(&set, RdbChange::Replace).network_change())
            .rejects(&set, ContractError::Intent);
        let delete = DeleteInstanceACLRules::request(DB, &ranges)?;
        let proof = review(&delete, RdbChange::Remove).network_change();
        let case = approved(&proof);
        let _ = case
            .client::<DeleteInstanceACLRules>(&[])
            .prepare(&delete, case.intent)?;
    }
    let half = ACLRuleRequest::object()?.with(ACLRuleRequest::IP, "0.0.0.0/1")?;
    let nested = ACLRuleRequest::object()?.with(ACLRuleRequest::IP, "0.0.0.0/2")?;
    let last = ACLRuleRequest::object()?.with(ACLRuleRequest::IP, "192.0.0.0/2")?;
    let other = ACLRuleRequest::object()?.with(ACLRuleRequest::IP, "8000::/1")?;
    let items = [&half, &nested, &last, &other];
    let set = SetInstanceACLRules::request(DB, &items)?;
    let proof = review(&set, RdbChange::Replace).network_change();
    let case = approved(&proof);
    let _ = case
        .client::<SetInstanceACLRules>(&[])
        .prepare(&set, case.intent)?;
    Ok(())
}

#[test]
fn acl_ranges_mutable_allowlist_and_cardinality_are_checked_before_dispatch() -> Result<()> {
    let allow = ACLRuleRequest::object()?.with(ACLRuleRequest::IP, "0.0.0.0/0")?;
    let items = [&allow];
    let add = AddInstanceACLRules::request(DB, &items)?;
    approved(&review(&add, RdbChange::Append).network_change())
        .rejects(&add, ContractError::Intent);
    let clear = SetInstanceACLRules::request(DB, &[])?;
    approved(&review(&clear, RdbChange::Replace).network_change())
        .rejects(&clear, ContractError::Intent);
    let req = DeleteInstanceACLRules::request(DB, &["192.0.2.1/24"])?;
    approved(&review(&req, RdbChange::Remove).network_change()).rejects(&req, ContractError::Value);
    let req = DeleteInstanceACLRules::request(DB, &["::1/128", "0:0:0:0:0:0:0:1/128"])?;
    approved(&review(&req, RdbChange::Remove).network_change())
        .rejects(&req, ContractError::Duplicate);
    let item = InstanceSettingInput::object()?
        .with(InstanceSettingInput::NAME, "init_only")?
        .with(InstanceSettingInput::VALUE, "on")?;
    let items = [&item];
    let set = SetInstanceSettings::request(DB, &items)?;
    let approved_names = RdbEvidence::Settings(id(DB), &["work_mem"]);
    approved(
        &review(&set, RdbChange::Replace)
            .interruption()
            .evidence(approved_names),
    )
    .rejects(&set, ContractError::Intent);
    let names = ["work_mem"; 257];
    let remove = DeleteInstanceSettings::request(DB, &names)?;
    approved(
        &review(&remove, RdbChange::Remove)
            .interruption()
            .evidence(approved_names),
    )
    .rejects(&remove, ContractError::Limit);
    Ok(())
}
