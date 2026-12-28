use super::*;

fn denied(capacity: RabbitMqCapacity<'_>, error: ContractError) -> Result<()> {
    let volume = volume()?;
    let public = Public::object()?;
    let endpoint = Endpoint::object()?.with(Endpoint::PUBLIC, &public)?;
    let choices = [&endpoint];
    let request = Create::request(fields(&volume, &choices))?;
    protected(&order(&capacity)).rejects(&request, error);
    Ok(())
}

#[test]
fn unknown_disabled_expired_and_beta_offers_do_not_grant_capacity() -> Result<()> {
    for row in [
        node().replace("available\"", "out_of_stock\""),
        node().replace("available\"", "unrecognized\""),
        node().replace("disabled\":false", "disabled\":true"),
        node().replace("beta\":false", "beta\":true"),
    ] {
        with_offer(&row, &release(), |capacity| denied(capacity, Denied))?;
    }
    for version in [
        release().replace("disabled\":false", "disabled\":true"),
        release().replace("beta\":false", "beta\":true"),
        release().replace("2027-01-01", "2025-01-02"),
        release().replace("2027-01-01", "2020-01-01"),
    ] {
        with_offer(&node(), &version, |capacity| denied(capacity, Denied))?;
    }
    with_offer(&node(), &release(), |capacity| {
        denied(
            RabbitMqCapacity {
                version: "2.1",
                ..capacity
            },
            Scope,
        )?;
        denied(
            RabbitMqCapacity {
                node_type: "another",
                ..capacity
            },
            Scope,
        )?;
        denied(
            RabbitMqCapacity {
                storage: "sbs_15k",
                ..capacity
            },
            Scope,
        )?;
        denied(
            RabbitMqCapacity {
                storage: "unknown_type",
                ..capacity
            },
            Denied,
        )?;
        for version in ["02.00", "v2", "2.1.0", "preview", "4294967296.1"] {
            denied(
                RabbitMqCapacity {
                    version,
                    ..capacity
                },
                Value,
            )?;
        }
        Ok(())
    })
}

#[test]
fn bounds_apply_to_both_per_node_and_total_storage() -> Result<()> {
    with_offer(&node(), &release(), |capacity| {
        for (nodes, bytes, max_nodes, max_bytes) in [
            (0, FIVE_GB, 3, u64::MAX),
            (1, 0, 3, u64::MAX),
            (4, FIVE_GB, 3, u64::MAX),
            (3, FIVE_GB, 3, 14_999_999_999),
            (1, 999_999_999, 3, u64::MAX),
            (1, 5_000_000_001, 3, u64::MAX),
            (1, 21_000_000_000, 3, u64::MAX),
            (u32::MAX, u64::MAX, u32::MAX, u64::MAX),
        ] {
            denied(
                RabbitMqCapacity {
                    nodes,
                    bytes_per_node: bytes,
                    max_nodes,
                    max_bytes,
                    ..capacity
                },
                Limit,
            )?;
        }
        let source = get(&active())?;
        let current = source.data()?;
        let upgrade = review::<Upgrade>(Some(DEP)).current(&current);
        for (bytes, nodes) in [(1_000_000_000, 1), (FIVE_GB, 1), (10_000_000_000, 3)] {
            let proposed = RabbitMqCapacity {
                bytes_per_node: bytes,
                nodes,
                max_bytes: 50_000_000_000,
                ..capacity
            };
            let choice = upgrade.change(Change::Upgrade(&proposed));
            cx(&choice).rejects(
                &Upgrade::request(DEP)?.with(Upgrade::VOLUME_SIZE_BYTES, bytes)?,
                Denied,
            );
        }
        Ok(())
    })
}

#[test]
fn bad_catalog_shapes_and_wrong_versions_are_not_usable() -> Result<()> {
    let choice = review::<Nodes>(None);
    for (row, error) in [
        (node().replace("fr-par", "nl-ams"), Scope),
        (node().replace("vcpus\":2", "vcpus\":0"), Value),
        (node().replace("8000000000", "0"), Value),
        (node().replace("20000000000", "1"), Value),
        (
            node().replace("chunk_size_bytes\":\"1000000000", "chunk_size_bytes\":\"0"),
            Value,
        ),
        (
            node().replace(&format!("node-types/{NODE}"), "node-types/other"),
            Scope,
        ),
        (format!("{},{}", node(), node()), Duplicate),
    ] {
        bad(
            cx(&choice),
            Nodes::request()?,
            &page("node_types", &row),
            error,
        );
    }
    let choice = review::<Versions>(None);
    bad(
        cx(&choice),
        Versions::request()?.with(Versions::VERSION, "2.1")?,
        &page("versions", &release()),
        Scope,
    );
    bad(
        cx(&choice),
        Versions::request()?,
        &page("versions", &release().replace("fr-par", "nl-ams")),
        Scope,
    );
    cx(&choice).rejects(
        &Versions::request()?.with(Versions::VERSION, "preview")?,
        Value,
    );
    let future = release().replace("2.0", "preview");
    one(&cx(&choice).exchange(
        Versions::request()?,
        Method::Get,
        &format!("{BASE}/versions"),
        None,
        &page("versions", &future),
    ));
    Ok(())
}

#[test]
fn explicit_networks_and_no_implicit_defaults() -> Result<()> {
    use mq::EndpointSpecPrivateNetworkDetails as Private;
    with_offer(&node(), &release(), |capacity| {
        let volume = volume()?;
        let public = Public::object()?;
        let open = Endpoint::object()?.with(Endpoint::PUBLIC, &public)?;
        let network = Private::object()?.with(Private::PRIVATE_NETWORK_ID, NET)?;
        let private = Endpoint::object()?.with(Endpoint::PRIVATE_NETWORK, &network)?;
        let both = [&open, &private];
        let both_access = [PUBLIC, private_access()];
        let private_access_only = [private_access()];
        let choice = review::<Create>(None).change(Change::Create {
            name: "jobs",
            admin: "operator",
            tags: &[],
            capacity: &capacity,
            endpoints: &both_access,
        });
        let case = protected(&choice);
        let create = || Create::request(fields(&volume, &both));
        let reply = deployment(
            "ready",
            &format!("{},{}", endpoint(OTHER, false), endpoint(EP, true)),
        )
        .replace("[\"blue\"]", "[]");
        let _ = case.exchange(create()?,Method::Post,&format!("{BASE}/deployments"),
            Some(&format!(r#"{{"project_id":"{PROJECT}","name":"jobs","node_count":1,"node_type":"{NODE}","user_name":"operator","password":"XXXXXXXXXXXXXXXX","volume":{{"type":"sbs_5k","size_bytes":5000000000}},"endpoints":[{{"public":{{}}}},{{"private_network":{{"private_network_id":"{NET}"}}}}],"version":"2.0"}}"#)),&reply);
        bad(case, create()?, &reply.replace(NET, OTHER), Scope);
        let no_tags = active().replace("[\"blue\"]", "[]");
        bad(case, create()?, &no_tags, Scope);
        let private_only = choice.change(Change::Create {
            name: "jobs",
            admin: "operator",
            tags: &[],
            capacity: &capacity,
            endpoints: &private_access_only,
        });
        bad(
            protected(&private_only),
            Create::request(fields(&volume, &[&private]))?,
            &no_tags,
            Scope,
        );
        let duplicate = choice.change(Change::Create {
            name: "jobs",
            admin: "operator",
            tags: &[],
            capacity: &capacity,
            endpoints: &[PUBLIC, PUBLIC],
        });
        protected(&duplicate).rejects(
            &Create::request(fields(&volume, &[&open, &open]))?,
            Duplicate,
        );
        case.rejects(&Create::request(fields(&volume, &[]))?, Limit);
        case.rejects(&create()?.with(Create::TAGS, &["extra"])?, Denied);
        case.rejects(
            &Create::request(Fields {
                node_count: 3,
                ..fields(&volume, &both)
            })?,
            Denied,
        );
        case.rejects(
            &Create::request(fields(&Volume::object()?, &both))?,
            Missing,
        );
        for (input, error) in [
            (
                Fields {
                    project_id: OTHER,
                    ..fields(&volume, &both)
                },
                Scope,
            ),
            (
                Fields {
                    user_name: "other",
                    ..fields(&volume, &both)
                },
                Denied,
            ),
            (
                Fields {
                    password: "short",
                    ..fields(&volume, &both)
                },
                Value,
            ),
            (
                Fields {
                    version: "9.9",
                    ..fields(&volume, &both)
                },
                Denied,
            ),
            (
                Fields {
                    name: "other",
                    ..fields(&volume, &both)
                },
                Denied,
            ),
        ] {
            case.rejects(&Create::request(input)?, error);
        }
        Ok(())
    })
}

#[test]
fn only_approved_capacity_may_be_reported() -> Result<()> {
    with_offer(&node(), &release(), |capacity| {
        let volume = volume()?;
        let public = Public::object()?;
        let endpoint = Endpoint::object()?.with(Endpoint::PUBLIC, &public)?;
        let endpoints = [&endpoint];
        for reply in [
            active().replace(NODE, "other"),
            active().replace("2.0", "2.1"),
            active().replace("sbs_5k", "sbs_15k"),
            active().replace("5000000000", "6000000000"),
            active().replace("node_count\":1", "node_count\":3"),
            active()
                .replace("node_count\":1", "node_count\":3")
                .replace("ready", "creating"),
        ] {
            bad(
                protected(&order(&capacity)),
                Create::request(fields(&volume, &endpoints))?,
                &reply.replace("[\"blue\"]", "[]"),
                Scope,
            );
        }
        Ok(())
    })
}
