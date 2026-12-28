use super::*;
use ContractError::*;

mod effects;

#[test]
fn review_is_compact_required_and_distinguishes_the_products() -> Result<()> {
    assert!(core::mem::size_of::<Review<'_>>() <= 128);
    let binding = paris(Target::Namespace(id(NS)));
    let request = cr::GetNamespace::request(NS)?;
    let cx = container(&binding, Change::Observe);
    for intent in [
        super::Intent::default(),
        super::Intent::default().registry(Review::default()),
        super::Intent::default()
            .registry(Review::eligible_artifacts(&binding))
            .experimental(),
    ] {
        Case { intent, ..cx }.rejects(&request, Intent);
    }
    container(&milan(binding.target), Change::Observe).rejects(&request, Scope);
    container(
        &Binding {
            account: org(),
            ..binding
        },
        Change::Observe,
    )
    .rejects(&request, Scope);
    container(&paris(namespace()), Change::Observe).rejects(&request, Scope);
    let org_only = Binding {
        account: org(),
        ..binding
    };
    Case {
        account: org(),
        ..container(&org_only, Change::Observe)
    }
    .rejects(&request, Scope);
    let binding = milan(namespace());
    let request = ar::GetNamespace::request(NS)?;
    let cx = physical(&binding, Change::Observe);
    for intent in [
        super::Intent::default().experimental(),
        super::Intent::default().registry(Review::eligible_artifacts(&binding)),
        super::Intent::default()
            .experimental()
            .registry(Review::container(&binding)),
    ] {
        Case { intent, ..cx }.rejects(&request, Intent);
    }
    physical(&paris(namespace()), Change::Observe).rejects(&request, Route);
    physical(&milan(Target::Namespace(id(NS))), Change::Observe).rejects(&request, Scope);
    physical(&milan(Target::PhysicalRegistry(id(NS))), Change::Observe).rejects(&request, Scope);
    Ok(())
}

#[test]
fn owner_filters_cannot_expand_a_project_selection() -> Result<()> {
    let inventory = paris(Target::Containers);
    let cx = container(&inventory, Change::Observe);
    cx.rejects(&cr::ListNamespaces::request()?, Missing);
    cx.rejects(
        &cr::ListNamespaces::request()?.with(cr::ListNamespaces::PROJECT_ID, NEXT)?,
        Scope,
    );
    cx.rejects(
        &cr::ListNamespaces::request()?.with(cr::ListNamespaces::ORGANIZATION_ID, ORG)?,
        Scope,
    );
    cx.rejects(
        &cr::ListNamespaces::request()?
            .with(cr::ListNamespaces::ORGANIZATION_ID, ORG)?
            .with(cr::ListNamespaces::PROJECT_ID, PROJECT)?,
        Combination,
    );
    let create = container(
        &inventory,
        Change::CreateNamespace {
            name: "demo",
            public: false,
            quota: SLOT,
        },
    );
    create.rejects(&cr::CreateNamespace::request("demo")?, Missing);
    create.rejects(
        &cr::CreateNamespace::request("demo")?
            .with(cr::CreateNamespace::PROJECT_ID, PROJECT)?
            .with(cr::CreateNamespace::ORGANIZATION_ID, ORG)?,
        Combination,
    );
    let inventory = milan(Target::PhysicalRegistries);
    let cx = physical(&inventory, Change::Observe);
    cx.rejects(&ar::ListRegistries::request()?, Combination);
    cx.rejects(
        &ar::ListRegistries::request()?
            .with(ar::ListRegistries::ORGANIZATION_ID, ORG)?
            .with(ar::ListRegistries::PROJECT_ID, PROJECT)?,
        Combination,
    );
    cx.rejects(
        &ar::ListRegistries::request()?.with(ar::ListRegistries::ORGANIZATION_ID, ORG)?,
        Scope,
    );
    cx.rejects(
        &ar::ListRegistries::request()?.with(ar::ListRegistries::PROJECT_ID, NEXT)?,
        Scope,
    );
    cx.rejects(&ar::CreateRegistry::request("demo", NEXT)?, Scope);
    Ok(())
}

#[test]
fn require_exact_distinct_parent_chains_and_bound_inventory() -> Result<()> {
    container(&paris(tag()), Change::Observe).rejects(&cr::GetTag::request(NEXT)?, Scope);
    container(&paris(image()), Change::Observe).rejects(&cr::ListTags::request(NEXT)?, Scope);
    let alias = Target::Image {
        namespace: id(IMAGE),
        image: id(IMAGE),
    };
    container(&paris(alias), Change::Observe).rejects(&cr::GetImage::request(IMAGE)?, Duplicate);
    let namespace_binding = paris(Target::Namespace(id(NS)));
    let cx = container(&namespace_binding, Change::Observe);
    cx.rejects(&cr::ListImages::request()?, Missing);
    cx.rejects(
        &cr::ListImages::request()?.with(cr::ListImages::NAMESPACE_ID, NEXT)?,
        Scope,
    );
    let req = cr::ListImages::request()?.with(cr::ListImages::PROJECT_ID, PROJECT)?;
    for (ids, error) in [
        (&[][..], Missing),
        (&[id(NS), id(NS)][..], Duplicate),
        (&[id(NS); 101][..], Limit),
    ] {
        container(&paris(Target::ImageInventory(ids)), Change::Observe).rejects(&req, error);
    }
    let ids = [id(NS)];
    let inventory = paris(Target::ImageInventory(&ids));
    let cx = container(&inventory, Change::Observe);
    cx.rejects(&cr::ListImages::request()?, Missing);
    cx.rejects(&req.with(cr::ListImages::NAMESPACE_ID, NS)?, Scope);
    physical(&milan(Target::PhysicalRegistry(id(REG))), Change::Observe)
        .rejects(&ar::ListNamespaces::request(NEXT)?, Scope);
    physical(&milan(namespace()), Change::Observe)
        .rejects(&ar::ListRepositories::request(NEXT)?, Scope);
    physical(&milan(repository()), Change::Observe)
        .rejects(&ar::ListArtifacts::request(NEXT)?, Scope);
    physical(&milan(artifact()), Change::Observe).rejects(&ar::GetArtifact::request(NEXT)?, Scope);
    let alias = Target::Artifact {
        registry: id(REG),
        namespace: id(NS),
        repository: id(REPO),
        artifact: id(REG),
    };
    physical(&milan(alias), Change::Observe).rejects(&ar::GetArtifact::request(REG)?, Duplicate);
    Ok(())
}

#[test]
fn names_ids_paths_limits_and_page_bounds() -> Result<()> {
    let inventory = paris(Target::Containers);
    for name in [
        "",
        " ",
        "../ns",
        "ns/a",
        "A",
        ".private",
        "name%2Fvalue",
        "bad\0id",
        "trailing-",
    ] {
        container(
            &inventory,
            Change::CreateNamespace {
                name,
                public: false,
                quota: SLOT,
            },
        )
        .rejects(
            &cr::CreateNamespace::request(name)?.with(cr::CreateNamespace::PROJECT_ID, PROJECT)?,
            Value,
        );
    }
    let binding = paris(Target::Namespace(id(NS)));
    let cx = container(&binding, Change::Observe);
    for name in [
        "a//b", "a/../b", "a___b", "a..b", "ab:tag", "a/", "a/-b", "a@digest",
    ] {
        cx.rejects(
            &cr::ListImages::request()?
                .with(cr::ListImages::NAMESPACE_ID, NS)?
                .with(cr::ListImages::NAME, name)?,
            Value,
        );
    }
    for name in ["-bad", ".bad", "path/tag", "bad?tag", "tag ", "@latest"] {
        container(&paris(image()), Change::Observe).rejects(
            &cr::ListTags::request(IMAGE)?.with(cr::ListTags::NAME, name)?,
            Value,
        );
    }
    container(&paris(image()), Change::Observe).rejects(
        &cr::ListTags::request(IMAGE)?.with(cr::ListTags::NAME, &"a".repeat(129))?,
        Limit,
    );
    for n in [0, 101] {
        cx.rejects(
            &cr::ListImages::request()?.with(cr::ListImages::PAGE_SIZE, n)?,
            Limit,
        );
    }
    let binding = milan(repository());
    let cx = physical(&binding, Change::Observe);
    for n in [0, -1] {
        cx.rejects(
            &ar::ListArtifacts::request(REPO)?.with(ar::ListArtifacts::PAGE, n)?,
            Value,
        );
    }
    cx.rejects(
        &ar::ListArtifacts::request(REPO)?.with(ar::ListArtifacts::TAGS_FILTER, "future")?,
        Value,
    );
    for bad in [
        "not-a-uuid",
        "00000000-0000-0000-0000-000000000000",
        "../registry",
        "a%2fb",
    ] {
        cx.rejects(&ar::GetRepository::request(bad)?, Value);
    }
    physical(&milan(namespace()), Change::Observe).rejects(
        &ar::ListRepositories::request(NS)?.with(ar::ListRepositories::NAME, "a/b")?,
        Value,
    );
    Ok(())
}
