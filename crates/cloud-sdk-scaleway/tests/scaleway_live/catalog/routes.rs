use super::*;
use cloud_sdk_scaleway::identity::{Region, Zone};

pub(super) const READS: &[Read] = &[
    entry!(
        edge_services::v1beta1::api::ListPlans,
        Locality::Global,
        Op::request()?
    ),
    entry!(
        product_catalog::v2alpha1::public_catalog::ListPublicCatalogProducts,
        Locality::Global,
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        instance::v1::api::ListServersTypes,
        Locality::Zonal(Zone::FrPar1),
        Op::request()?.with(Op::PER_PAGE, 3)?
    ),
    entry!(
        instance::v1::api::ListVolumesTypes,
        Locality::Zonal(Zone::FrPar1),
        Op::request()?.with(Op::PER_PAGE, 3)?
    ),
    entry!(
        block::v1::api::ListVolumeTypes,
        Locality::Zonal(Zone::FrPar1),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        k8s::v1::api::ListVersions,
        Locality::Regional(Region::FrPar),
        Op::request()?
    ),
    entry!(
        k8s::v1::api::ListClusterTypes,
        Locality::Regional(Region::FrPar),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        lb::v1::zoned::ListLbTypes,
        Locality::Zonal(Zone::FrPar1),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        rdb::v1::api::ListDatabaseEngines,
        Locality::Regional(Region::FrPar),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        rdb::v1::api::ListNodeTypes,
        Locality::Regional(Region::FrPar),
        Op::request(false)?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        functions::v1beta1::api::ListFunctionRuntimes,
        Locality::Regional(Region::FrPar),
        Op::request()?
    ),
    entry!(
        vpc_gw::v2::api::ListGatewayTypes,
        Locality::Zonal(Zone::FrPar1),
        Op::request()?
    ),
    entry!(
        redis::v1::api::ListClusterVersions,
        Locality::Zonal(Zone::FrPar1),
        Op::request(false, false, false)?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        redis::v1::api::ListNodeTypes,
        Locality::Zonal(Zone::FrPar1),
        Op::request(false)?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        file::v1alpha1::api::ListFileSystemTypes,
        Locality::Regional(Region::FrPar),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        apple_silicon::v1alpha1::api::ListOS,
        Locality::Zonal(Zone::FrPar3),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        apple_silicon::v1alpha1::api::ListServerTypes,
        Locality::Zonal(Zone::FrPar3),
        Op::request()?
    ),
    entry!(
        serverless_sqldb::v1alpha1::api::ListVersions,
        Locality::Regional(Region::FrPar),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        datalab::v1beta1::api::ListClusterVersions,
        Locality::Regional(Region::FrPar),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        datalab::v1beta1::api::ListNodeTypes,
        Locality::Regional(Region::FrPar),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        datalab::v1beta1::api::ListNotebookVersions,
        Locality::Regional(Region::FrPar),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        datawarehouse::v1beta1::api::ListPresets,
        Locality::Regional(Region::FrPar),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        datawarehouse::v1beta1::api::ListVersions,
        Locality::Regional(Region::FrPar),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        kafka::v1alpha1::api::ListNodeTypes,
        Locality::Regional(Region::FrPar),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        kafka::v1alpha1::api::ListVersions,
        Locality::Regional(Region::FrPar),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        interlink::v1beta1::api::ListPops,
        Locality::Regional(Region::FrPar),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        s2s_vpn::v1alpha1::api::ListVpnGatewayTypes,
        Locality::Regional(Region::FrPar),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        transactional_email::v1alpha1::api::ListOffers,
        Locality::Regional(Region::FrPar),
        Op::request()?
    ),
    entry!(
        block::v1alpha1::api::ListVolumeTypes,
        Locality::Zonal(Zone::FrPar1),
        Op::request()?.with(Op::PAGE_SIZE, 3)?
    ),
    entry!(
        instance::v2alpha1::api::ListServerTypes,
        Locality::Zonal(Zone::FrPar1),
        Op::request()?
    ),
    entry!(
        instance::v2alpha1::volume::ListVolumeTypes,
        Locality::Zonal(Zone::FrPar1),
        Op::request()?
    ),
];
