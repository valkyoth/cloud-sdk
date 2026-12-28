use super::*;
use crate::wire::scalar::Timestamp;
use mq::{
    CreateDeployment as Create, CreateDeploymentFields as Fields, EndpointSpec as Endpoint,
    EndpointSpecPublicDetails as Public, ListNodeTypes as Nodes, ListVersions as Versions,
    UpgradeDeployment as Upgrade, VolumeInput as Volume,
};

mod limits;

fn node() -> String {
    format!(
        r#"{{"stock_status":"available","name":"{NODE}","description":"dedicated","vcpus":2,"memory_bytes":"8000000000","disabled":false,"beta":false,"instance_range":"dedicated","available_volume_types":[{{"type":"sbs_5k","description":"block","min_size_bytes":"1000000000","max_size_bytes":"20000000000","chunk_size_bytes":"1000000000"}}],"region":"fr-par","srn":"srn://messageq.scw.eu/regions/fr-par/node-types/{NODE}"}}"#
    )
}

fn release() -> String {
    format!(
        r#"{{"version":"{VERSION}","end_of_life":"2027-01-01T00:00:00Z","disabled":false,"beta":false,"region":"fr-par","srn":"srn://messageq.scw.eu/regions/fr-par/versions/{VERSION}"}}"#
    )
}

fn with_offer(
    row: &str,
    version: &str,
    check: impl FnOnce(RabbitMqCapacity<'_>) -> Result<()>,
) -> Result<()> {
    let list = Nodes::request()?
        .with(Nodes::PAGE, 1)?
        .with(Nodes::PAGE_SIZE, 2)?
        .with(Nodes::ORDER_BY, "vcpus_asc")?;
    let nodes = cx(&review::<Nodes>(None)).exchange(
        list,
        Method::Get,
        &format!("{BASE}/node-types?order_by=vcpus_asc&page=1&page_size=2"),
        None,
        &page("node_types", row),
    );
    one(&nodes);
    let list = Versions::request()?
        .with(Versions::ORDER_BY, "version_desc")?
        .with(Versions::PAGE, 1)?
        .with(Versions::PAGE_SIZE, 5)?
        .with(Versions::VERSION, VERSION)?;
    let versions = cx(&review::<Versions>(None)).exchange(
        list,
        Method::Get,
        &format!("{BASE}/versions?order_by=version_desc&page=1&page_size=5&version=2.0"),
        None,
        &page("versions", version),
    );
    one(&versions);
    let node = nodes
        .data()?
        .get(mq::ListNodeTypesResponse::NODE_TYPES)?
        .required()?
        .iter()
        .next()
        .ok_or(Missing)??;
    let release = versions
        .data()?
        .get(mq::ListVersionsResponse::VERSIONS)?
        .required()?
        .iter()
        .next()
        .ok_or(Missing)??;
    check(RabbitMqCapacity {
        node: &node,
        node_type: NODE,
        release: &release,
        version: VERSION,
        now: Timestamp::parse("2025-01-02T00:00:00Z")?,
        allow_beta: false,
        storage: "sbs_5k",
        nodes: 1,
        bytes_per_node: FIVE_GB,
        max_nodes: 3,
        max_bytes: 15_000_000_000,
    })
}

fn order<'a>(capacity: &'a RabbitMqCapacity<'a>) -> RabbitMqReview<'a> {
    review::<Create>(None).change(Change::Create {
        name: "jobs",
        admin: "operator",
        tags: &[],
        capacity,
        endpoints: &[PUBLIC],
    })
}

fn volume() -> Result<Record<'static, Volume>> {
    Volume::object()?
        .with(Volume::TYPE_, "sbs_5k")?
        .with(Volume::SIZE_BYTES, FIVE_GB)
}

fn fields<'a>(
    volume: &'a Record<'a, Volume>,
    endpoints: &'a [&'a Record<'a, Endpoint>],
) -> Fields<'a> {
    Fields {
        project_id: PROJECT,
        name: "jobs",
        node_type: NODE,
        node_count: 1,
        user_name: "operator",
        password: "XXXXXXXXXXXXXXXX",
        volume,
        endpoints,
        version: VERSION,
    }
}

#[test]
fn explicit_provisioning_and_partial_observations() -> Result<()> {
    with_offer(&node(), &release(), |capacity| {
        let volume = volume()?;
        let public = Public::object()?;
        let endpoint = Endpoint::object()?.with(Endpoint::PUBLIC, &public)?;
        let choices = [&endpoint];
        let choice = order(&capacity).change(Change::Create {
            name: "jobs",
            admin: "operator",
            tags: &["blue"],
            capacity: &capacity,
            endpoints: &[PUBLIC],
        });
        let case = protected(&choice);
        let request = Create::request(fields(&volume, &choices))?.with(Create::TAGS, &["blue"])?;
        cx(&choice).rejects(&request, Denied);
        let origin = case.client::<Create>(&[]);
        let prepared = ok(origin.prepare(&request, case.intent));
        let mut storage = PlanStorage::new();
        assert!(
            prepared
                .review(decision(Risk::Mutation), &mut storage)
                .is_err()
        );
        let mut unchecked = decision(Risk::BillableMutation);
        if let Decision::Confirm { remote, .. } = &mut unchecked {
            *remote = RemoteState::Unchecked;
        }
        assert!(prepared.review(unchecked, &mut storage).is_err());
        let result = case.exchange(request,Method::Post,&format!("{BASE}/deployments"),
            Some(&format!(r#"{{"project_id":"{PROJECT}","name":"jobs","tags":["blue"],"node_count":1,"node_type":"{NODE}","user_name":"operator","password":"XXXXXXXXXXXXXXXX","volume":{{"type":"sbs_5k","size_bytes":5000000000}},"endpoints":[{{"public":{{}}}}],"version":"2.0"}}"#)),&active());
        assert_eq!(
            result.data()?.rabbitmq_state()?,
            TaskState::Known(State::Succeeded)
        );
        let partial = format!(
            r#"{{"id":"{DEP}","project_id":"{PROJECT}","organization_id":"{ORG}","name":"jobs","region":"fr-par","status":"creating"}}"#
        );
        let response = protected(&order(&capacity)).exchange(Create::request(fields(&volume,&choices))?,
            Method::Post,&format!("{BASE}/deployments"),
            Some(&format!(r#"{{"project_id":"{PROJECT}","name":"jobs","node_count":1,"node_type":"{NODE}","user_name":"operator","password":"XXXXXXXXXXXXXXXX","volume":{{"type":"sbs_5k","size_bytes":5000000000}},"endpoints":[{{"public":{{}}}}],"version":"2.0"}}"#)),&partial);
        assert_eq!(
            response.data()?.rabbitmq_state()?,
            TaskState::Known(State::Running)
        );
        Ok(())
    })
}

#[test]
fn upgrade_increases_exactly_one_dimension() -> Result<()> {
    let source = get(&active())?;
    let current = source.data()?;
    let url = format!("{BASE}/deployments/{DEP}/upgrade");
    with_offer(&node(), &release(), |capacity| {
        let scale = RabbitMqCapacity {
            nodes: 3,
            ..capacity
        };
        let disk = RabbitMqCapacity {
            bytes_per_node: 10_000_000_000,
            ..capacity
        };
        let action = review::<Upgrade>(Some(DEP)).current(&current);
        let selected = action.change(Change::Upgrade(&scale));
        let case = cx(&selected);
        let request = Upgrade::request(DEP)?.with(Upgrade::NODE_COUNT, 3)?;
        let origin = case.client::<Upgrade>(&[]);
        let prepared = ok(origin.prepare(&request, case.intent));
        let mut storage = PlanStorage::new();
        assert!(
            prepared
                .review(decision(Risk::BillableMutation), &mut storage)
                .is_err()
        );
        assert!(
            prepared
                .review(decision(Risk::Destructive), &mut storage)
                .is_err()
        );
        let reply = case.exchange(
            request,
            Method::Post,
            &url,
            Some(r#"{"node_count":3}"#),
            &active().replace("ready", "upgrading"),
        );
        assert_eq!(
            reply.data()?.rabbitmq_state()?,
            TaskState::Known(State::Running)
        );
        let _ = case.exchange(
            Upgrade::request(DEP)?.with(Upgrade::NODE_COUNT, 3)?,
            Method::Post,
            &url,
            Some(r#"{"node_count":3}"#),
            &active().replace("node_count\":1", "node_count\":3"),
        );
        let _ = cx(&action.change(Change::Upgrade(&disk))).exchange(
            Upgrade::request(DEP)?.with(Upgrade::VOLUME_SIZE_BYTES, 10_000_000_000)?,
            Method::Post,
            &url,
            Some(r#"{"volume_size_bytes":10000000000}"#),
            &active().replace("5000000000", "10000000000"),
        );
        bad(
            case,
            Upgrade::request(DEP)?.with(Upgrade::NODE_COUNT, 3)?,
            &active()
                .replace("ready", "upgrading")
                .replace("blue", "outside"),
            Scope,
        );
        case.rejects(&Upgrade::request(DEP)?, Combination);
        case.rejects(
            &Upgrade::request(DEP)?.with_null(Upgrade::NODE_COUNT)?,
            Combination,
        );
        case.rejects(
            &Upgrade::request(DEP)?
                .with(Upgrade::NODE_COUNT, 3)?
                .with_null(Upgrade::VOLUME_SIZE_BYTES)?,
            Combination,
        );
        case.rejects(
            &Upgrade::request(DEP)?
                .with(Upgrade::NODE_COUNT, 3)?
                .with(Upgrade::VOLUME_SIZE_BYTES, 10_000_000_000)?,
            Combination,
        );
        case.rejects(
            &Upgrade::request(DEP)?.with(Upgrade::NODE_COUNT, 1)?,
            Denied,
        );
        cx(&action.change(Change::Upgrade(&capacity))).rejects(
            &Upgrade::request(DEP)?.with(Upgrade::NODE_COUNT, 1)?,
            Denied,
        );
        bad(
            case,
            Upgrade::request(DEP)?.with(Upgrade::NODE_COUNT, 3)?,
            &active(),
            Scope,
        );
        bad(
            case,
            Upgrade::request(DEP)?.with(Upgrade::NODE_COUNT, 3)?,
            &active()
                .replace("ready", "upgrading")
                .replace("node_count\":1", "node_count\":4"),
            Scope,
        );
        Ok(())
    })
}
