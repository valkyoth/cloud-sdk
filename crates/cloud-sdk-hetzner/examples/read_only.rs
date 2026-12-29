//! Builds a paginated read-only Hetzner public-image catalog request.

use cloud_sdk::operation::{PreparationStorage, PrepareOperation};
use cloud_sdk_hetzner::cloud::catalog::{CatalogListEndpoint, CatalogListRequest, PublicImageKind};
use cloud_sdk_hetzner::pagination::{Page, PerPage};

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let endpoint = CatalogListEndpoint::PublicImages(PublicImageKind::System);
    let request = CatalogListRequest::new(endpoint)
        .with_page(Page::new(1)?)?
        .with_per_page(PerPage::new(25)?)?;
    let mut target = [0_u8; 64];
    let prepared = request.prepare(PreparationStorage::new(&mut target, &mut []))?;
    let request = prepared.transport_request();
    assert_eq!(request.method(), cloud_sdk::Method::Get);
    assert_eq!(
        request.target().as_str(),
        "/images?type=system&page=1&per_page=25"
    );
    Ok(())
}
