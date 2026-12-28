use super::super::super::analytics::lab::{Action, Cluster as Choice, Existing, State};
use super::*;
use crate::control::datalab::v1beta1::api::*;

const BASE: &str = "/datalab/v1beta1/regions/fr-par";
const MAIN: &str = "DDL-PLAY2-MICRO";
const WORKER: &str = "DDL-POP2-2C-8G";

fn plan() -> Choice<'static> {
    Choice {
        name: "sales",
        spark: "4.0.0",
        main: MAIN,
        worker: WORKER,
        workers: 2,
        storage: 20_000_000_000,
        notebook: true,
        network: rid(NETWORK),
    }
}
fn prior() -> Existing<'static> {
    Existing {
        id: rid(ITEM),
        network: rid(NETWORK),
        workers: 2,
        state: State::Ready,
    }
}
fn cluster() -> String {
    format!(
        r#"{{"id":"{ITEM}","project_id":"{PROJECT}","srn":"srn://datalab.scw.eu/regions/fr-par/datalabs/{ITEM}","name":"sales","region":"fr-par","status":"ready","main":{{"node_type":"{MAIN}","spark_ui_url":"https://spark.example.com/","spark_master_url":"spark://10.1.1.3:7077"}},"worker":{{"node_type":"{WORKER}","node_count":2}},"private_network_id":"{NETWORK}","has_notebook":true,"notebook_url":"https://notebook.example.com/lab","spark_version":"4.0.0","total_storage":{{"type":"sbs_5k","size":20000000000}}}}"#
    )
}

#[test]
fn provision_main_group_notebook_network_and_bytes() -> Result<()> {
    let main = CreateDatalabRequestSparkMain::object()?
        .with(CreateDatalabRequestSparkMain::NODE_TYPE, MAIN)?;
    let worker = CreateDatalabRequestSparkWorker::object()?
        .with(CreateDatalabRequestSparkWorker::NODE_TYPE, WORKER)?
        .with(CreateDatalabRequestSparkWorker::NODE_COUNT, 2)?;
    let volume = VolumeInput::object()?
        .with(VolumeInput::TYPE_, "sbs_5k")?
        .with(VolumeInput::SIZE, 20_000_000_000)?;
    let create = CreateDatalab::request(CreateDatalabFields {
        project_id: PROJECT,
        name: "sales",
        main: &main,
        worker: &worker,
        has_notebook: true,
        spark_version: "4.0.0",
        total_storage: &volume,
        private_network_id: NETWORK,
    })?;
    let choice = plan();
    let approval = Change::Lab(Action::Create(&choice));
    let out = cluster();
    for other in [
        Choice {
            notebook: false,
            ..choice
        },
        Choice {
            workers: 4,
            ..choice
        },
        Choice {
            network: rid(OTHER),
            ..choice
        },
    ] {
        review(&Change::Lab(Action::Create(&other))).rejects(&create, ContractError::Intent);
    }
    for bad in [
        out.replace(NETWORK, OTHER),
        out.replace("4.0.0", "3.4.0"),
        out.replace("20000000000", "25000000000"),
    ] {
        invalid(review(&approval), &create, &bad, ContractError::Scope);
    }
    let body = format!(
        r#"{{"project_id":"{PROJECT}","name":"sales","main":{{"node_type":"{MAIN}"}},"worker":{{"node_type":"{WORKER}","node_count":2}},"has_notebook":true,"spark_version":"4.0.0","total_storage":{{"type":"sbs_5k","size":20000000000}},"private_network_id":"{NETWORK}"}}"#
    );
    let response = review(&approval).exchange(
        create,
        Method::Post,
        &format!("{BASE}/datalabs"),
        Some(&body),
        &out,
    );
    assert_eq!(response.data()?.cluster_state()?, State::Ready);
    Ok(())
}

#[test]
fn scoped_inventory_resize_and_delete() -> Result<()> {
    let out = cluster();
    let path = format!("{BASE}/datalabs/{ITEM}");
    let listing = read().exchange(
        ListDatalabs::request()?
            .with(ListDatalabs::PAGE_SIZE, 2)?
            .with(ListDatalabs::PROJECT_ID, PROJECT)?,
        Method::Get,
        &format!("{BASE}/datalabs?project_id={PROJECT}&page_size=2"),
        None,
        &page("datalabs", &out),
    );
    assert_eq!(listing.page().and_then(Page::total), Some(1));
    let _ = read().exchange(GetDatalab::request(ITEM)?, Method::Get, &path, None, &out);
    let resize = UpdateDatalab::request(ITEM)?.with(UpdateDatalab::NODE_COUNT, 3)?;
    let choice = Change::Lab(Action::Update(prior(), Some(3)));
    invalid(review(&choice), &resize, &out, ContractError::Scope);
    let resized = out.replace("node_count\":2", "node_count\":3");
    let _ = review(&choice).exchange(
        resize,
        Method::Patch,
        &path,
        Some(r#"{"node_count":3}"#),
        &resized,
    );
    let reply = review(&Change::Lab(Action::Delete(Existing {
        workers: 3,
        ..prior()
    })))
    .exchange(
        DeleteDatalab::request(ITEM)?,
        Method::Delete,
        &path,
        None,
        &resized.replace("ready", "deleting"),
    );
    assert_eq!(reply.data()?.cluster_state()?, State::Deleting);
    Ok(())
}

#[test]
fn spark_notebook_and_filtered_milan_offerings() -> Result<()> {
    let spark = r#"{"name":"Spark","versions":[{"version":"4.0.0","region":"fr-par","disabled":false,"beta":false,"srn":"srn://datalab.scw.eu/regions/fr-par/cluster-versions/4.0.0"}]}"#;
    let _ = catalog().exchange(
        ListClusterVersions::request()?,
        Method::Get,
        &format!("{BASE}/cluster-versions"),
        None,
        &page("clusters", spark),
    );
    let notebook = r#"{"name":"JupyterLab","versions":[{"version":"4.4.0","region":"fr-par","disabled":false,"beta":false,"srn":"srn://datalab.scw.eu/regions/fr-par/notebook-versions/4.4.0"}]}"#;
    let _ = catalog().exchange(
        ListNotebookVersions::request()?.with(ListNotebookVersions::ORDER_BY, "name_asc")?,
        Method::Get,
        &format!("{BASE}/notebook-versions?order_by=name_asc"),
        None,
        &page("notebooks", notebook),
    );
    let node = format!(
        r#"{{"name":"{WORKER}","stock_status":"available","region":"it-mil","vcpus":2,"memory_gigabytes":8,"vram_gigabytes":0,"gpus":0,"disabled":false,"beta":false,"targets":["worker"],"srn":"srn://datalab.scw.eu/regions/it-mil/node-types/{WORKER}"}}"#
    );
    let milan = Case {
        locality: Locality::Regional(Region::ItMil),
        ..catalog()
    };
    let request = ListNodeTypes::request()?
        .with(ListNodeTypes::RESOURCE_TYPE, "cpu")?
        .with(ListNodeTypes::TARGETS, &["worker"])?;
    invalid(
        milan,
        &request,
        &page("node_types", &node.replace("worker", "notebook")),
        ContractError::Scope,
    );
    let _ = milan.exchange(
        request,
        Method::Get,
        "/datalab/v1beta1/regions/it-mil/node-types?targets=worker&resource_type=cpu",
        None,
        &page("node_types", &node),
    );
    Ok(())
}

#[test]
fn precise_scope_untrusted_urls_and_bounded_resize() -> Result<()> {
    let out = cluster();
    for invalid_url in [
        "https://other.example.com/lab?token=redacted",
        "https://user@other.example.com",
        "file:///tmp/x",
    ] {
        invalid(
            read(),
            &GetDatalab::request(ITEM)?,
            &out.replace("https://notebook.example.com/lab", invalid_url),
            ContractError::Value,
        );
    }
    for bad in [
        out.replace("10.1.1.3", "127.0.0.1"),
        out.replace("20000000000", "0"),
        out.replace("true", "false"),
    ] {
        invalid(
            read(),
            &GetDatalab::request(ITEM)?,
            &bad,
            ContractError::Value,
        );
    }
    let list = ListDatalabs::request()?.with(ListDatalabs::PROJECT_ID, PROJECT)?;
    invalid(
        read(),
        &list,
        &format!(r#"{{"datalabs":[{out},{out}],"total_count":2}}"#),
        ContractError::Duplicate,
    );
    invalid(
        read(),
        &list,
        &page("datalabs", &out.replace(PROJECT, OTHER)),
        ContractError::Scope,
    );
    for workers in [0, 257] {
        review(&Change::Lab(Action::Update(prior(), Some(workers)))).rejects(
            &UpdateDatalab::request(ITEM)?.with(UpdateDatalab::NODE_COUNT, workers)?,
            ContractError::Value,
        );
    }
    for state in [
        State::Deleted,
        State::Locked,
        State::Pending,
        State::Unknown,
    ] {
        let stale = Existing { state, ..prior() };
        review(&Change::Lab(Action::Delete(stale)))
            .rejects(&DeleteDatalab::request(ITEM)?, ContractError::Intent);
    }
    Ok(())
}
