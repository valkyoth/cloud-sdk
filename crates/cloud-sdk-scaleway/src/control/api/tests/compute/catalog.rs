use super::*;
use v1::*;

fn public_catalog() -> Case<'static> {
    Case {
        account: AccountScope::Unscoped,
        locality: Locality::Zonal(Zone::FrPar1),
        intent: Intent::default(),
    }
}

#[test]
fn v1_server_gpu_info_preserves_null_absent_and_typed_values() -> Result<()> {
    // Reduced Instance v1 /products/servers rows from scaleway-cli v2.69.0:
    // test-create-server-errors-error-already-attached-additional-volume-id
    // and test-server-volume-update-attach-invalid-volume-uuid.
    let body = r#"{"servers":{
        "COPARM1-16C-64G":{"ncpus":16,"ram":68719476736,"gpu":0,"gpu_info":null,
            "per_volume_constraint":{"l_ssd":{"min_size":0,"max_size":0}}},
        "DEV1-S":{"ncpus":2,"ram":2147483648,"gpu":0},
        "L4-1-24G":{"ncpus":8,"ram":51539607552,"gpu":1,
            "gpu_info":{"gpu_manufacturer":"NVIDIA","gpu_name":"L4","gpu_memory":25769803776}}
    }}"#;
    let response = public_catalog()
        .compute_exchange(
            ListServersTypes::request()?.with(ListServersTypes::PER_PAGE, 3)?,
            Method::Get,
            &format!("{INSTANCE}/products/servers?per_page=3"),
            None,
            Reply {
                status: StatusCode::OK,
                body,
                total: Some(b"68"),
                reject: false,
            },
        )?
        .ok_or(ContractError::Missing)?;
    assert_eq!(response.page().map(Page::count), Some(3));
    response
        .data()?
        .get(ListServersTypesResponse::SERVERS)?
        .required()?
        .visit(|label, server| {
            let info = server.get(ServerType::GPU_INFO)?;
            match label {
                "COPARM1-16C-64G" => assert!(matches!(info, Presence::Null)),
                "DEV1-S" => assert!(matches!(info, Presence::Absent)),
                "L4-1-24G" => {
                    let gpu = info.required()?;
                    assert_eq!(
                        gpu.get(ServerTypeGPUInfo::GPU_MEMORY)?.required()?,
                        25_769_803_776
                    );
                }
                _ => return Err(ContractError::Value),
            }
            Ok(())
        })
}

#[test]
fn v1_server_gpu_info_does_not_relax_other_types_or_bounds() -> Result<()> {
    for fields in [
        r#""gpu_info":[]"#,
        r#""gpu_info":{"gpu_memory":-1}"#,
        r#""gpu_info":{"gpu_name":false}"#,
        r#""gpu_info":null,"network":null"#,
        r#""gpu_info":null,"volumes_constraint":{"min_size":2,"max_size":1}"#,
    ] {
        let body = format!(r#"{{"servers":{{"DEV1-S":{{"ncpus":2,"ram":2147483648,{fields}}}}}}}"#);
        let _ = public_catalog().compute_exchange(
            ListServersTypes::request()?.with(ListServersTypes::PER_PAGE, 3)?,
            Method::Get,
            &format!("{INSTANCE}/products/servers?per_page=3"),
            None,
            Reply {
                status: StatusCode::OK,
                body: &body,
                total: Some(b"1"),
                reject: true,
            },
        )?;
    }
    Ok(())
}

#[test]
fn v1_volume_capabilities_and_byte_limits_are_typed() -> Result<()> {
    let response = public_catalog().header_page(
        ListVolumesTypes::request()?.with(ListVolumesTypes::PER_PAGE, 3)?,
        &format!("{INSTANCE}/products/volumes?per_page=3"),
        r#"{"volumes":{"l_ssd":{"display_name":"Local SSD","capabilities":{"snapshot":true},
            "constraints":{"min":1000000000,"max":50000000000}}}}"#,
    )?;
    response
        .data()?
        .get(ListVolumesTypesResponse::VOLUMES)?
        .required()?
        .visit(|label, volume| {
            assert_eq!(label, "l_ssd");
            let flags = volume.get(VolumeType::CAPABILITIES)?.required()?;
            assert!(flags.get(VolumeTypeCapabilities::SNAPSHOT)?.required()?);
            let sizes = volume.get(VolumeType::CONSTRAINTS)?.required()?;
            assert_eq!(
                sizes.get(VolumeTypeConstraints::MAX)?.required()?,
                50_000_000_000
            );
            Ok(())
        })
}

#[test]
fn alpha_server_gpu_info_uses_alpha_fields_and_nullable_metadata() -> Result<()> {
    // Reduced fr-par-1 GET /server-types (no query) in scaleway-cli v2.69.0
    // test-server-get-compatible-types-dev1s.cassette.yaml, body SHA-256 1f7f52d57c1a...
    let response = public_catalog().exchange(
        alpha::ListServerTypes::request()?,
        Method::Get,
        &format!("{ALPHA}/server-types"),
        None,
        r#"{"server_types":[
            {"name":"BASIC2-A12C-24G","vcpu_count":12,"memory":25769803776,"gpu_count":0,
                "gpu_info":null,"spot_info":{"availability":"unavailable"}},
            {"name":"L4-1-24G","vcpu_count":8,"memory":51539607552,"gpu_count":1,
                "gpu_info":{"manufacturer":"NVIDIA","name":"L4","memory":25769803776}}
        ],"total_count":2}"#,
    );
    let types = response
        .data()?
        .get(alpha::ListServerTypesResponse::SERVER_TYPES)?
        .required()?;
    assert_eq!(types.len(), 2);
    let mut rows = types.iter();
    let cpu = rows.next().ok_or(ContractError::Missing)??;
    assert!(matches!(
        cpu.get(alpha::ServerType::GPU_INFO)?,
        Presence::Null
    ));
    let gpu = rows.next().ok_or(ContractError::Missing)??;
    let info = gpu.get(alpha::ServerType::GPU_INFO)?.required()?;
    assert_eq!(
        info.get(alpha::ServerTypeGpuInfo::MEMORY)?.required()?,
        25_769_803_776
    );
    Ok(())
}

#[test]
fn alpha_server_gpu_info_does_not_relax_other_types_or_bounds() -> Result<()> {
    for fields in [
        r#""vcpu_count":2,"gpu_info":false"#,
        r#""vcpu_count":2,"gpu_info":{"memory":-1}"#,
        r#""vcpu_count":2,"gpu_info":null,"limits":null"#,
        r#""vcpu_count":0,"gpu_info":null"#,
    ] {
        let body = format!(
            r#"{{"server_types":[{{"name":"DEV1-S","memory":2147483648,{fields}}}],"total_count":1}}"#
        );
        public_catalog().rejects_body(
            &alpha::ListServerTypes::request()?,
            &format!("{ALPHA}/server-types"),
            &body,
        );
    }
    Ok(())
}
