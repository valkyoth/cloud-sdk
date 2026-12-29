//! Prepares a source-locked repeated Image query without a network client.

use cloud_sdk::operation::{PreparationStorage, PrepareOperation};
use cloud_sdk_hetzner::cloud::images::ImageEndpoint;
use cloud_sdk_hetzner::prepared::HetznerPreparedOperation;
use cloud_sdk_hetzner::query::{
    SourceLockedQuery, SourceQueryArgument, SourceQueryOperation, SourceQueryParameter,
    SourceQueryText,
};

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let available = SourceQueryText::new("available")?;
    let system = SourceQueryText::new("system")?;
    let snapshot = SourceQueryText::new("snapshot")?;
    let arguments = [
        SourceQueryArgument::text(SourceQueryParameter::Status, available),
        SourceQueryArgument::text(SourceQueryParameter::Type, system),
        SourceQueryArgument::text(SourceQueryParameter::Type, snapshot),
    ];
    let query = SourceLockedQuery::try_new(SourceQueryOperation::LIST_IMAGES, &arguments)?;
    let operation = HetznerPreparedOperation::query(ImageEndpoint::List, query);

    let mut target = [0_u8; 96];
    let prepared = operation.prepare(PreparationStorage::new(&mut target, &mut []))?;
    assert_eq!(
        prepared.transport_request().target().as_str(),
        "/images?status=available&type=system&type=snapshot"
    );
    Ok(())
}
