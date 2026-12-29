//! Decode an exact version from a synthetic registry response, without network I/O.

use cloud_sdk::{
    rate_limit::WallClockTimestamp,
    transport::{HeaderSensitivity, ResponseBuffer, ResponseMetadata, StatusCode},
};
use cloud_sdk_cratesio::{
    endpoint::OfficialCratesIoEndpoint,
    identifiers::{CrateName, Version},
    versions::{VersionRequest, VersionResponse},
    wire::JsonResponsePolicy,
};

const SAMPLE: &[u8] = include_bytes!("../src/versions/fixtures/find_version.json");

fn main() -> Result<(), Box<dyn core::error::Error>> {
    let request = VersionRequest::detail(CrateName::new("serde")?, Version::new("1.0.0")?);
    let mut target = [0; 128];
    assert_eq!(
        request.write_target(&mut target)?.as_str(),
        "/api/v1/crates/serde/1.0.0"
    );

    // In a real application VersionClient supplies this exchange and checks the origin.
    let mut bytes = [0; SAMPLE.len()];
    let mut headers = [0; 512];
    let mut response = ResponseBuffer::new(&mut bytes, SAMPLE.len(), &mut headers);
    {
        let mut attempt = response.writer().begin_attempt()?;
        attempt.body_mut()?.copy_from_slice(SAMPLE);
        attempt.headers_mut()?.try_push(
            "content-type",
            b"application/json",
            HeaderSensitivity::Public,
        )?;
        attempt.commit(StatusCode::OK, SAMPLE.len(), ResponseMetadata::EMPTY)?;
    }

    let success = JsonResponsePolicy::new(StatusCode::OK, SAMPLE.len())?
        .admit(response, WallClockTimestamp::new(0))?;
    let VersionResponse::Version(record) =
        request.decode(OfficialCratesIoEndpoint::production_api(), success)?
    else {
        return Err("expected a single version".into());
    };
    // These are expected properties, not proof of a downloaded archive.
    assert_eq!(record.crate_size()?, 1234);
    assert!(!record.yanked()?);
    println!(
        "Sample version: {} bytes, {}-byte checksum",
        record.crate_size()?,
        record.checksum()?.len()
    );
    Ok(())
}
