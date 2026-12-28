use super::*;

#[test]
fn provision_requires_matching_owner_visibility_name_and_capacity() -> Result<()> {
    let inventory = paris(Target::Containers);
    let create =
        cr::CreateNamespace::request("demo")?.with(cr::CreateNamespace::PROJECT_ID, PROJECT)?;
    let cx = |name, public, quota| {
        container(
            &inventory,
            Change::CreateNamespace {
                name,
                public,
                quota,
            },
        )
    };
    cx("other", false, SLOT).rejects(&create, Intent);
    cx("demo", true, SLOT).rejects(&create, Intent);
    for quota in [
        Quota {
            used: 0,
            maximum: 0,
        },
        Quota {
            used: 1,
            maximum: 2,
        },
    ] {
        cx("demo", false, quota).rejects(&create, Limit);
    }
    cx("demo", false, SLOT).rejects(&create.with(cr::CreateNamespace::IS_PUBLIC, true)?, Intent);
    let physical_inventory = milan(Target::PhysicalRegistries);
    let create = ar::CreateRegistry::request("demo", PROJECT)?;
    let cx =
        |name, key, quota| physical(&physical_inventory, Change::Provision { name, key, quota });
    cx("other", None, SLOT).rejects(&create, Intent);
    cx("demo", Some(KEY), SLOT).rejects(&create, Intent);
    cx("demo", Some(""), SLOT).rejects(&create, Intent);
    for quota in [
        Quota {
            used: 1,
            maximum: 1,
        },
        Quota {
            used: u64::MAX,
            maximum: u64::MAX,
        },
    ] {
        cx("demo", None, quota).rejects(&create, Limit);
    }
    cx("demo", None, SLOT).rejects(
        &create.with(ar::CreateRegistry::DEFAULT_KMS_KEY_ID, KEY)?,
        Intent,
    );
    let binding = milan(artifact());
    let tag = ar::CreateArtifactTag::request(ART, "latest")?;
    physical(
        &binding,
        Change::CreateTag {
            name: "other",
            quota: SLOT,
        },
    )
    .rejects(&tag, Intent);
    physical(
        &binding,
        Change::CreateTag {
            name: "latest",
            quota: Quota {
                used: 1,
                maximum: 1,
            },
        },
    )
    .rejects(&tag, Limit);
    Ok(())
}

#[test]
fn a_description_does_not_authorize_publication_key_change_or_empty_patch() -> Result<()> {
    let binding = paris(Target::Namespace(id(NS)));
    let desc = container(&binding, Change::Description);
    desc.rejects(&cr::UpdateNamespace::request(NS)?, Missing);
    desc.rejects(
        &cr::UpdateNamespace::request(NS)?
            .with(cr::UpdateNamespace::DESCRIPTION, "new")?
            .with(cr::UpdateNamespace::IS_PUBLIC, true)?,
        Intent,
    );
    desc.rejects(
        &cr::UpdateNamespace::request(NS)?
            .with(cr::UpdateNamespace::DESCRIPTION, "bad\0description")?,
        Value,
    );
    desc.rejects(
        &cr::UpdateNamespace::request(NS)?
            .with(cr::UpdateNamespace::DESCRIPTION, &"x".repeat(4097))?,
        Limit,
    );
    container(&binding, Change::Visibility(Visibility::Public)).rejects(
        &cr::UpdateNamespace::request(NS)?.with_null(cr::UpdateNamespace::IS_PUBLIC)?,
        Intent,
    );
    container(&binding, Change::Visibility(Visibility::Private)).rejects(
        &cr::UpdateNamespace::request(NS)?.with(cr::UpdateNamespace::IS_PUBLIC, true)?,
        Intent,
    );
    let binding = paris(image());
    let cx = container(&binding, Change::Visibility(Visibility::Private));
    cx.rejects(&cr::UpdateImage::request(IMAGE, "public")?, Intent);
    cx.rejects(&cr::UpdateImage::request(IMAGE, "inherit")?, Intent);
    cx.rejects(
        &cr::UpdateImage::request(IMAGE, "visibility_unknown")?,
        Value,
    );
    cx.rejects(&cr::UpdateImage::request(IMAGE, "future")?, Value);
    container(&binding, Change::Observe)
        .rejects(&cr::UpdateImage::request(IMAGE, "private")?, Intent);

    let binding = milan(Target::PhysicalRegistry(id(REG)));
    physical(&binding, Change::Description).rejects(&ar::UpdateRegistry::request(REG)?, Missing);
    physical(&binding, Change::Description).rejects(
        &ar::UpdateRegistry::request(REG)?
            .with(ar::UpdateRegistry::DESCRIPTION, "")?
            .with(ar::UpdateRegistry::DEFAULT_KMS_KEY_ID, KEY)?,
        Intent,
    );
    let binding = milan(namespace());
    let cx = physical(&binding, Change::SetKey(KEY));
    cx.rejects(
        &ar::UpdateNamespace::request(NS)?.with(ar::UpdateNamespace::KMS_KEY_ID, NEXT)?,
        Intent,
    );
    cx.rejects(
        &ar::UpdateNamespace::request(NS)?.with(ar::UpdateNamespace::KMS_KEY_ID, "invalid")?,
        Value,
    );
    cx.rejects(
        &ar::UpdateNamespace::request(NS)?.with(ar::UpdateNamespace::DESCRIPTION, "")?,
        Intent,
    );
    assert_eq!(
        ar::UpdateNamespace::request(NS)?
            .with_null(ar::UpdateNamespace::KMS_KEY_ID)
            .err(),
        Some(Value)
    );
    Ok(())
}

#[test]
fn deletions_require_exact_review_even_when_a_parent_matches() -> Result<()> {
    container(&paris(image()), Change::Observe).rejects(&cr::DeleteImage::request(IMAGE)?, Intent);
    container(&paris(tag()), Change::DeleteTree)
        .rejects(&cr::DeleteTag::request(TAG, false)?, Intent);
    container(&paris(tag()), Change::DeleteTag { force: false })
        .rejects(&cr::DeleteTag::request(TAG, true)?, Intent);
    physical(&milan(repository()), Change::Observe)
        .rejects(&ar::DeleteRepository::request(REPO)?, Intent);
    physical(&milan(repository()), Change::DeleteTree)
        .rejects(&ar::DeleteArtifacts::request(&[ART])?, Intent);
    let parent = milan(repository());
    let cx = physical(&parent, Change::DeleteArtifacts(&[ART, NEXT]));
    cx.rejects(&ar::DeleteArtifacts::request(&[])?, Value);
    cx.rejects(&ar::DeleteArtifacts::request(&[ART])?, Intent);
    cx.rejects(&ar::DeleteArtifacts::request(&[NEXT, ART])?, Intent);
    cx.rejects(&ar::DeleteArtifacts::request(&[REPO])?, Scope);
    for (ids, error) in [
        (&[ART, ART][..], Duplicate),
        (&["bad"][..], Value),
        (&[ART; 101][..], Limit),
    ] {
        physical(&parent, Change::DeleteArtifacts(ids))
            .rejects(&ar::DeleteArtifacts::request(ids)?, error);
    }
    let binding = milan(artifact());
    let cx = physical(&binding, Change::DeleteArtifactTags(&["one", "two"]));
    cx.rejects(&ar::DeleteArtifactTags::request(ART, &[])?, Value);
    cx.rejects(
        &ar::DeleteArtifactTags::request(ART, &["two", "one"])?,
        Intent,
    );
    cx.rejects(
        &ar::DeleteArtifactTags::request(NEXT, &["one", "two"])?,
        Scope,
    );
    for (names, error) in [
        (&["one", "one"][..], Duplicate),
        (&[""][..], Value),
        (&["bad,tag"][..], Value),
        (&["tag"; 101][..], Limit),
    ] {
        physical(&binding, Change::DeleteArtifactTags(names))
            .rejects(&ar::DeleteArtifactTags::request(ART, names)?, error);
    }
    Ok(())
}
