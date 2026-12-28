use super::*;
use fip::{
    AttachFlexibleIP as Attach, DeleteMACAddr as Remove, DetachFlexibleIP as Detach,
    DuplicateMACAddr as DuplicateMac, GenerateMACAddr as Generate, MoveMACAddr as Move,
};

const NEXT: &str = "dddddddd-dddd-4ddd-8ddd-dddddddddddd";
const TWO: MetalTarget<'_> = MetalTarget {
    server: NEXT,
    used: 62,
};

fn pair(a: &str, b: &str) -> String {
    format!(r#"{{"total_count":2,"flexible_ips":[{a},{b}]}}"#)
}

#[test]
fn same_group_transfer_and_detach_observations() -> Result<()> {
    let source = Some(SERVER);
    let group = [
        lease(IP, source, Some(MAC))?,
        lease(OTHER, source, Some(MAC))?,
    ];
    let attach = Net::Attach {
        group: &group,
        from: source,
        target: TWO,
    };
    let a = ip(IP, "updating", None, Some(MAC));
    let b = ip(OTHER, "attached", Some(NEXT), Some(MAC));
    let _ = cx(&net::<Attach>(&[], attach)).exchange(
        Attach::request(&[IP, OTHER], NEXT)?,
        Method::Post,
        &format!("{BASE}/attach"),
        Some(&format!(
            r#"{{"fips_ids":["{IP}","{OTHER}"],"server_id":"{NEXT}"}}"#
        )),
        &pair(&b, &a),
    );
    let detach = Net::Detach {
        group: &group,
        from: SERVER,
    };
    let a = ip(IP, "detaching", source, Some(MAC));
    let b = ip(OTHER, "detaching", None, Some(MAC));
    let response = cx(&net::<Detach>(&[], detach)).exchange(
        Detach::request(&[IP, OTHER])?,
        Method::Post,
        &format!("{BASE}/detach"),
        Some(&format!(r#"{{"fips_ids":["{IP}","{OTHER}"]}}"#)),
        &pair(&b, &a),
    );
    response.data()?.check_metal_detach(&group)?;
    let wrong = [
        lease(IP, Some(NEXT), Some(MAC))?,
        lease(OTHER, Some(NEXT), Some(MAC))?,
    ];
    assert_eq!(response.data()?.check_metal_detach(&wrong), Err(Scope));
    assert_eq!(response.data()?.check_metal_detach(&[]), Err(Scope));
    let split = Net::Split {
        group: &group,
        from: SERVER,
        ip: IP,
    };
    let result = cx(&net::<Detach>(&[], split)).exchange(
        Detach::request(&[IP])?,
        Method::Post,
        &format!("{BASE}/detach"),
        Some(&format!(r#"{{"fips_ids":["{IP}"]}}"#)),
        &page("flexible_ips", &ip(IP, "ready", None, None)),
    );
    result
        .data()?
        .check_metal_detach(&[lease(IP, source, Some(MAC))?])?;
    assert_eq!(result.data()?.check_metal_detach(&group), Err(Scope));
    Ok(())
}

#[test]
fn detach_validates_echoed_source_and_mac_before_returning_a_response() -> Result<()> {
    use schema::Source;
    let group = [
        lease(IP, Some(SERVER), Some(MAC))?,
        lease(OTHER, Some(SERVER), Some(MAC))?,
    ];
    let whole = Net::Detach {
        group: &group,
        from: SERVER,
    };
    let split = Net::Split {
        group: &group,
        from: SERVER,
        ip: IP,
    };
    let both = [IP, OTHER];
    let one = [IP];
    for (change, ids) in [(whole, &both[..]), (split, &one[..])] {
        let review = net::<Detach>(&[], change);
        let cx = cx(&review);
        let request = Detach::request(ids)?;
        let subject = intent::Subject {
            destination: cx.client::<Detach>(&[]).destination(),
            intent: cx.intent,
            fields: &request.values,
        };
        subject.check(&Detach::SPEC)?;
        for bad in [
            ip(IP, "detaching", Some(NEXT), Some(MAC)),
            ip(IP, "detaching", Some(SERVER), Some("02:00:5e:10:00:02")),
        ] {
            let body = if ids.len() == 1 {
                page("flexible_ips", &bad)
            } else {
                pair(&bad, &ip(OTHER, "detaching", None, None))
            };
            let data = crate::wire::json::decode(body.as_bytes(), 4096)?;
            assert_eq!(subject.check_result(&Detach::SPEC, &data), Err(Scope));
        }
    }
    Ok(())
}

#[test]
fn explicit_mac_generation_duplication_move_and_removal() -> Result<()> {
    let server = Some(SERVER);
    let vacant = lease(IP, None, None)?;
    let generate = Net::Generate {
        ip: &vacant,
        kind: "kvm",
    };
    let _ = cx(&net::<Generate>(&[IP], generate)).exchange(
        Generate::request(IP, "kvm")?,
        Method::Post,
        &format!("{BASE}/{IP}/mac"),
        Some(r#"{"mac_type":"kvm"}"#),
        &ip(IP, "ready", None, Some(MAC)),
    );
    let source = lease(IP, server, Some(MAC))?;
    let target = lease(OTHER, server, None)?;
    let duplicate = Net::Duplicate {
        source: &source,
        target: &target,
    };
    let result = cx(&net::<DuplicateMac>(&[OTHER], duplicate)).exchange(
        DuplicateMac::request(OTHER, IP)?,
        Method::Post,
        &format!("{BASE}/{OTHER}/mac/duplicate"),
        Some(&format!(r#"{{"duplicate_from_fip_id":"{IP}"}}"#)),
        &ip(OTHER, "attached", server, Some(MAC)),
    );
    let _ = result
        .data()?
        .metal_lease(project(), Zone::FrPar1, OTHER, server, Some(MAC))?;
    let action = Net::Move {
        source: &source,
        target: &target,
    };
    for reply in [
        ip(OTHER, "updating", server, Some(MAC)),
        ip(IP, "updating", server, None),
    ] {
        let _ = cx(&net::<Move>(&[IP], action)).exchange(
            Move::request(IP, OTHER)?,
            Method::Post,
            &format!("{BASE}/{IP}/mac/move"),
            Some(&format!(r#"{{"dst_fip_id":"{OTHER}"}}"#)),
            &reply,
        );
    }
    let _ = cx(&net::<Remove>(&[IP], Net::DeleteMac(&[source]))).exchange(
        Remove::request(IP)?,
        Method::Delete,
        &format!("{BASE}/{IP}/mac"),
        None,
        "",
    );
    Ok(())
}

#[test]
fn transfer_review_binds_members_source_and_destination_capacity() -> Result<()> {
    let source = Some(SERVER);
    let primary = lease(IP, source, Some(MAC))?;
    let secondary = lease(OTHER, source, Some(MAC))?;
    let group = [primary, secondary];
    let request = Attach::request(&[IP, OTHER], NEXT)?;
    let attach = |group, from, target| Net::Attach {
        group,
        from,
        target,
    };
    let exact = net::<Attach>(&[], attach(&group, source, TWO));
    let case = cx(&exact);
    case.rejects(&Attach::request(&[OTHER, IP], NEXT)?, Scope);
    case.rejects(&Attach::request(&[IP, IP], NEXT)?, Duplicate);
    case.rejects(&Attach::request(&[IP], NEXT)?, Denied);
    case.rejects(&Attach::request(&[IP, OTHER], OTHER)?, Denied);
    case.rejects(&Attach::request(&[IP; 65], NEXT)?, Limit);
    for (from, target, error) in [
        (None, TWO, Denied),
        (Some(OTHER), TWO, Denied),
        (source, TARGET, Denied),
        (source, MetalTarget { used: 63, ..TWO }, Limit),
    ] {
        cx(&net::<Attach>(&[], attach(&group, from, target))).rejects(&request, error);
    }
    let different = lease(OTHER, Some(NEXT), Some(MAC))?;
    let ungrouped = lease(IP, source, None)?;
    let other_mac = lease(OTHER, source, Some("02:00:5e:10:00:02"))?;
    let too_many = [primary; 65];
    for (members, error) in [
        (&[][..], Missing),
        (&[primary, primary], Duplicate),
        (&[primary, different], Scope),
        (&[primary, other_mac], Scope),
        (&[ungrouped, secondary], Denied),
        (&too_many, Limit),
    ] {
        cx(&net::<Attach>(
            &[],
            Net::Attach {
                group: members,
                from: source,
                target: TWO,
            },
        ))
        .rejects(&request, error);
    }
    for action in [
        Net::Detach {
            group: &group,
            from: OTHER,
        },
        Net::Detach {
            group: &group,
            from: SERVER,
        },
        Net::Split {
            group: &group,
            from: SERVER,
            ip: NEXT,
        },
        Net::Split {
            group: &group,
            from: NEXT,
            ip: IP,
        },
    ] {
        cx(&net::<Detach>(&[], action)).rejects(&Detach::request(&[IP])?, Denied);
    }
    Ok(())
}

#[test]
fn moves_require_a_real_source_and_a_vacant_reviewed_target() -> Result<()> {
    let source = lease(IP, Some(SERVER), Some(MAC))?;
    let vacant = lease(IP, Some(SERVER), None)?;
    let free = lease(OTHER, Some(SERVER), None)?;
    let foreign = lease(OTHER, Some(NEXT), None)?;
    let busy = lease(OTHER, Some(SERVER), Some(MAC))?;
    let move_ip = Move::request(IP, OTHER)?;
    for (from, to, error) in [
        (&source, &busy, Denied),
        (&vacant, &free, Denied),
        (&source, &vacant, Scope),
        (&busy, &free, Scope),
    ] {
        let action = Net::Move {
            source: from,
            target: to,
        };
        cx(&net::<Move>(&[IP], action)).rejects(&move_ip, error);
    }
    let same = Net::Move {
        source: &source,
        target: &vacant,
    };
    cx(&net::<Move>(&[IP], same)).rejects(&Move::request(IP, IP)?, Denied);
    let valid = Net::Move {
        source: &source,
        target: &free,
    };
    let choice = net::<Move>(&[IP], valid);
    cx(&choice).rejects(&Move::request(IP, NEXT)?, Scope);
    bad(
        cx(&choice),
        move_ip,
        &ip(NEXT, "updating", Some(SERVER), None),
        Scope,
    );
    for target in [&foreign, &busy] {
        let action = Net::Duplicate {
            source: &source,
            target,
        };
        cx(&net::<DuplicateMac>(&[OTHER], action))
            .rejects(&DuplicateMac::request(OTHER, IP)?, Denied);
    }
    let action = Net::Duplicate {
        source: &source,
        target: &free,
    };
    cx(&net::<DuplicateMac>(&[OTHER], action)).rejects(&DuplicateMac::request(OTHER, NEXT)?, Scope);
    cx(&net::<Remove>(&[IP], Net::DeleteMac(&[vacant]))).rejects(&Remove::request(IP)?, Denied);
    cx(&net::<Remove>(&[OTHER], Net::DeleteMac(&[source])))
        .rejects(&Remove::request(OTHER)?, Denied);
    for (ip, kind, error) in [
        (&vacant, "unknown_type", Value),
        (&vacant, "xen", Denied),
        (&source, "kvm", Denied),
    ] {
        cx(&net::<Generate>(&[IP], Net::Generate { ip, kind }))
            .rejects(&Generate::request(IP, "kvm")?, error);
    }
    Ok(())
}

#[test]
fn transfer_results_must_identify_the_requested_ips() -> Result<()> {
    let a = lease(IP, None, Some(MAC))?;
    let b = lease(OTHER, None, Some(MAC))?;
    let members = [a, b];
    let choice = net::<Attach>(
        &[],
        Net::Attach {
            group: &members,
            from: None,
            target: TWO,
        },
    );
    let row = ip(IP, "updating", Some(NEXT), Some(MAC));
    let second = ip(OTHER, "updating", Some(NEXT), Some(MAC));
    for (reply, error) in [
        (page("flexible_ips", &row), Scope),
        (pair(&row, &row), Duplicate),
        (pair(&row, &second).replace("count\":2", "count\":3"), Scope),
        (pair(&row, &second.replace(NEXT, SERVER)), Scope),
        (pair(&row, &second.replace(MAC, "02:00:5e:10:00:03")), Scope),
        (pair(&row, &second.replace(OTHER, KEY)), Scope),
        (pair(&row, &ip(OTHER, "ready", None, None)), Scope),
    ] {
        bad(
            cx(&choice),
            Attach::request(&[IP, OTHER], NEXT)?,
            &reply,
            error,
        );
    }
    let before = lease(IP, Some(SERVER), Some(MAC))?;
    let group = [before];
    let separate = net::<Detach>(
        &[],
        Net::Detach {
            group: &group,
            from: SERVER,
        },
    );
    bad(
        cx(&separate),
        Detach::request(&[IP])?,
        &page("flexible_ips", &ip(IP, "attached", Some(SERVER), Some(MAC))),
        Scope,
    );
    let unknown = lease(IP, None, None)?;
    let selection = net::<Generate>(
        &[IP],
        Net::Generate {
            ip: &unknown,
            kind: "kvm",
        },
    );
    bad(
        cx(&selection),
        Generate::request(IP, "kvm")?,
        &ip(IP, "ready", None, None),
        Missing,
    );
    bad(
        cx(&selection),
        Generate::request(IP, "kvm")?,
        &ip(IP, "ready", None, Some(MAC)).replace("kvm", "xen"),
        Scope,
    );
    Ok(())
}

#[test]
fn stable_move_results_cannot_invert_the_transfer() -> Result<()> {
    let source = lease(IP, None, Some(MAC))?;
    let target = lease(OTHER, None, None)?;
    let selection = net::<Move>(
        &[IP],
        Net::Move {
            source: &source,
            target: &target,
        },
    );
    let case = cx(&selection);
    for reply in [
        ip(IP, "ready", None, Some(MAC)),
        ip(OTHER, "ready", None, None),
    ] {
        bad(case, Move::request(IP, OTHER)?, &reply, Scope);
    }
    for reply in [
        ip(IP, "ready", None, None),
        ip(OTHER, "ready", None, Some(MAC)),
    ] {
        let _ = case.exchange(
            Move::request(IP, OTHER)?,
            Method::Post,
            &format!("{BASE}/{IP}/mac/move"),
            Some(&format!(r#"{{"dst_fip_id":"{OTHER}"}}"#)),
            &reply,
        );
    }
    Ok(())
}
