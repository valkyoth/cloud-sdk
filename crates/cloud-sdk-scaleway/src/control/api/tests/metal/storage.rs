use super::*;
use bm::{Schema, SchemaDisk as Disk, SchemaFilesystem as Fs, SchemaPartition as Partition};
use cloud_sdk_sanitization::SecretString;
use orders::INSTALL;

const DISK: MetalDisk<'static> = MetalDisk {
    device: "/dev/nvme0n1",
    bytes: 80_000_000_000,
};
const LAYOUT: &str = r#"{"disks":[{"device":"/dev/nvme0n1","partitions":[{"label":"root","number":1,"size":64424509440}]}],"filesystems":[{"device":"/dev/nvme0n1p1","format":"ext4","mountpoint":"/"}]}"#;

fn extent(number: u32, size: u64) -> Result<Record<'static, Partition>> {
    Partition::object()?
        .with(Partition::LABEL, "root")?
        .with(Partition::NUMBER, number)?
        .with(Partition::SIZE, size)
}
fn fs(name: &str) -> Result<Record<'_, Fs>> {
    Fs::object()?
        .with(Fs::DEVICE, name)?
        .with(Fs::FORMAT, "ext4")?
        .with(Fs::MOUNTPOINT, "/")
}
fn disk<'a>(name: &'a str, parts: &'a [&'a Record<'a, Partition>]) -> Result<Record<'a, Disk>> {
    Disk::object()?
        .with(Disk::DEVICE, name)?
        .with(Disk::PARTITIONS, parts)
}

#[test]
fn default_layout_and_bodyless_validation_use_exact_disk_bytes() -> Result<()> {
    let response = cx(&review::<bm::GetDefaultPartitioningSchema>(&[])).exchange(
        bm::GetDefaultPartitioningSchema::request(OFFER, OS)?,
        Method::Get,
        &format!("{BM}/partitioning-schemas/default?offer_id={OFFER}&os_id={OS}"),
        None,
        LAYOUT,
    );
    assert_eq!(
        response
            .data()?
            .get(bm::SchemaOutput::DISKS)?
            .required()?
            .len(),
        1
    );
    let extent = extent(1, 64_424_509_440)?;
    let parts = [&extent];
    let disk = disk(DISK.device, &parts)?;
    let fs = fs("/dev/nvme0n1p1")?;
    let disks = [&disk];
    let mounts = [&fs];
    let schema = Schema::object()?
        .with(Schema::DISKS, &disks)?
        .with(Schema::FILESYSTEMS, &mounts)?;
    let layout = Change::ValidateLayout {
        offer_id: OFFER,
        os_id: OS,
        disks: &[DISK],
    };
    let request = bm::ValidatePartitioningSchema::request(&schema, OFFER, OS)?;
    let _ = cx(&review::<bm::ValidatePartitioningSchema>(&[]).change(layout)).exchange(
        request,
        Method::Post,
        &format!("{BM}/partitioning-schemas/validate"),
        Some(&format!(
            r#"{{"partitioning_schema":{LAYOUT},"offer_id":"{OFFER}","os_id":"{OS}"}}"#
        )),
        "",
    );
    Ok(())
}

#[test]
fn reinstall_scopes_password_ssh_and_user_data() -> Result<()> {
    let plan = MetalInstall {
        credentials: true,
        user_data: true,
        network_boot: Some(("https://boot.example.invalid/init", true)),
        ..INSTALL
    };
    let approval = review::<bm::InstallServer>(&[SERVER])
        .state(READY)
        .change(Change::Install(&plan));
    let file = bm::File::object()?
        .with(bm::File::NAME, "startup")?
        .with(bm::File::CONTENT_TYPE, "text/plain")?
        .with(bm::File::CONTENT, b"data")?;
    let fake = SecretString::from_string(String::from("synthetic"));
    let result=ok(fake.try_with_secret(|password|->Result<_>{
        let request=bm::InstallServer::request(SERVER,OS,"web-1",&[KEY])?
            .with(bm::InstallServer::USER,"demo")?.with(bm::InstallServer::PASSWORD,password)?
            .with_null(bm::InstallServer::SERVICE_PASSWORD)?.with(bm::InstallServer::USER_DATA,&file)?
            .with(bm::InstallServer::NETWORK_BOOT_URL,"https://boot.example.invalid/init")?
            .with(bm::InstallServer::NETWORK_BOOT_PERSISTENT,true)?;
        assert_eq!(format!("{request:?}"),"Record([redacted])");
        let body=format!(r#"{{"os_id":"{OS}","hostname":"web-1","ssh_key_ids":["{KEY}"],"user":"demo","password":"synthetic","service_password":null,"user_data":{{"name":"startup","content_type":"text/plain","content":"ZGF0YQ=="}},"network_boot_url":"https://boot.example.invalid/init","network_boot_persistent":true}}"#);
        let item=server("ready",&format!(r#","install":{{"os_id":"{OS}","hostname":"web-1","ssh_key_ids":["{KEY}"],"status":"completed"}}"#));
        Ok(cx(&approval).exchange(request,Method::Post,&format!("{BM}/servers/{SERVER}/install"),Some(&body),&item))
    }))?;
    assert_eq!(
        result.data()?.metal_state(MetalGoal::Installed {
            os_id: OS,
            hostname: "web-1"
        })?,
        TaskState::Known(State::Succeeded)
    );
    let install = result.data()?.get(bm::Server::INSTALL)?.required()?;
    let keys = install.get(bm::ServerInstall::SSH_KEY_IDS)?.required()?;
    let observed = keys.iter().next().ok_or(Missing)??;
    assert_eq!(format!("{observed:?}"), "Observed([redacted])");
    assert!(observed.inspect(|v| v == KEY)?);
    Ok(())
}

#[test]
fn arithmetic_and_partition_identity_fail_closed() -> Result<()> {
    let capacity = [MetalDisk {
        bytes: u64::MAX,
        ..DISK
    }];
    let validation = review::<bm::ValidatePartitioningSchema>(&[]).change(Change::ValidateLayout {
        offer_id: OFFER,
        os_id: OS,
        disks: &capacity,
    });
    let grow = extent(1, 0)?.with(Partition::USE_ALL_AVAILABLE_SPACE, true)?;
    let first = extent(1, 1)?;
    let second = extent(2, 1)?;
    let huge = extent(1, u64::MAX)?;
    let zero = extent(0, 1)?;
    let empty = extent(1, 0)?;
    for (parts, error) in [
        ([&huge, &second], Limit),
        ([&grow, &second], Value),
        ([&first, &first], Value),
        ([&zero, &second], Value),
        ([&empty, &second], Value),
    ] {
        let record = disk(DISK.device, &parts)?;
        let disks = [&record];
        let layout = Schema::object()?.with(Schema::DISKS, &disks)?;
        cx(&validation).rejects(
            &bm::ValidatePartitioningSchema::request(&layout, OFFER, OS)?,
            error,
        );
    }
    let parts = [&first];
    let record = disk(DISK.device, &parts)?;
    let disks = [&record];
    let unknown = fs("/dev/nvme0n1p2")?;
    let mounts = [&unknown];
    let schema = Schema::object()?
        .with(Schema::DISKS, &disks)?
        .with(Schema::FILESYSTEMS, &mounts)?;
    cx(&validation).rejects(
        &bm::ValidatePartitioningSchema::request(&schema, OFFER, OS)?,
        Scope,
    );
    let limited = review::<bm::ValidatePartitioningSchema>(&[]).change(Change::ValidateLayout {
        offer_id: OFFER,
        os_id: OS,
        disks: &[MetalDisk { bytes: 0, ..DISK }],
    });
    cx(&limited).rejects(
        &bm::ValidatePartitioningSchema::request(&schema, OFFER, OS)?,
        Limit,
    );
    bad(
        cx(&review::<bm::GetDefaultPartitioningSchema>(&[])),
        bm::GetDefaultPartitioningSchema::request(OFFER, OS)?,
        &LAYOUT.replace("64424509440", "0"),
        Value,
    );
    Ok(())
}

#[test]
fn install_requires_matching_effects_ready_ownership_and_keys() -> Result<()> {
    let approval = review::<bm::InstallServer>(&[SERVER])
        .state(READY)
        .change(Change::Install(&INSTALL));
    let install = || bm::InstallServer::request(SERVER, OS, "web-1", &[KEY]);
    cx(&approval.state(MetalState {
        protected: true,
        ..READY
    }))
    .rejects(&install()?, Denied);
    cx(&approval).rejects(
        &bm::InstallServer::request(SERVER, OS, "web-1", &[])?,
        Missing,
    );
    cx(&approval).rejects(
        &bm::InstallServer::request(SERVER, OS, "web-1", &[KEY, KEY])?,
        Duplicate,
    );
    cx(&approval).rejects(
        &bm::InstallServer::request(SERVER, OS, "web-1", &[OTHER])?,
        Denied,
    );
    cx(&approval).rejects(
        &bm::InstallServer::request(SERVER, OS, "web..1", &[KEY])?,
        Value,
    );
    cx(&approval).rejects(
        &install()?.with(bm::InstallServer::PASSWORD, "synthetic")?,
        Denied,
    );
    cx(&approval).rejects(
        &install()?.with(bm::InstallServer::NETWORK_BOOT_PERSISTENT, true)?,
        Denied,
    );
    let unsafe_boot = MetalInstall {
        network_boot: Some(("http://boot.example.invalid/init", false)),
        ..INSTALL
    };
    cx(&approval.change(Change::Install(&unsafe_boot))).rejects(
        &install()?.with(
            bm::InstallServer::NETWORK_BOOT_URL,
            "http://boot.example.invalid/init",
        )?,
        Value,
    );
    bad(
        cx(&approval),
        install()?,
        &server(
            "ready",
            &format!(
                r#","install":{{"os_id":"{OS}","hostname":"web-1","ssh_key_ids":["{OTHER}"]}}"#
            ),
        ),
        Scope,
    );
    Ok(())
}

#[test]
fn raid_zfs_and_terminal_growth_have_distinct_consumers() -> Result<()> {
    use bm::{SchemaPool as Pool, SchemaRAID as Raid, SchemaZFS as Zfs};
    let devices = [
        MetalDisk {
            device: "/dev/sda",
            bytes: 100,
        },
        MetalDisk {
            device: "/dev/sdb",
            bytes: 100,
        },
    ];
    let validate = review::<bm::ValidatePartitioningSchema>(&[]).change(Change::ValidateLayout {
        offer_id: OFFER,
        os_id: OS,
        disks: &devices,
    });
    let root = extent(1, 80)?;
    let grow = Partition::object()?
        .with(Partition::LABEL, "zfs")?
        .with(Partition::NUMBER, 2)?
        .with(Partition::USE_ALL_AVAILABLE_SPACE, true)?;
    let parts = [&root, &grow];
    let a = disk("/dev/sda", &parts)?;
    let b = disk("/dev/sdb", &parts)?;
    let disks = [&a, &b];
    let raid = |level| {
        Raid::object()?
            .with(Raid::NAME, "/dev/md0")?
            .with(Raid::LEVEL, level)?
            .with(Raid::DEVICES, &["/dev/sda1", "/dev/sdb1"])
    };
    let root = fs("/dev/md0")?;
    let mounts = [&root];
    let pool = |members| {
        Pool::object()?
            .with(Pool::NAME, "zpve")?
            .with(Pool::TYPE_, "mirror")?
            .with(Pool::DEVICES, members)?
            .with(Pool::OPTIONS, &["ashift=12"])
    };
    let mirror = pool(&["/dev/sda2", "/dev/sdb2"])?;
    let pools = [&mirror];
    let zfs = Zfs::object()?.with(Zfs::POOLS, &pools)?;
    let array = raid("raid_level_1")?;
    let raids = [&array];
    let schema = Schema::object()?
        .with(Schema::DISKS, &disks)?
        .with(Schema::RAIDS, &raids)?
        .with(Schema::FILESYSTEMS, &mounts)?
        .with(Schema::ZFS, &zfs)?;
    let request = bm::ValidatePartitioningSchema::request(&schema, OFFER, OS)?;
    let body = format!(
        r#"{{"partitioning_schema":{{"disks":[{{"device":"/dev/sda","partitions":[{{"label":"root","number":1,"size":80}},{{"label":"zfs","number":2,"use_all_available_space":true}}]}},{{"device":"/dev/sdb","partitions":[{{"label":"root","number":1,"size":80}},{{"label":"zfs","number":2,"use_all_available_space":true}}]}}],"raids":[{{"name":"/dev/md0","level":"raid_level_1","devices":["/dev/sda1","/dev/sdb1"]}}],"filesystems":[{{"device":"/dev/md0","format":"ext4","mountpoint":"/"}}],"zfs":{{"pools":[{{"name":"zpve","type":"mirror","devices":["/dev/sda2","/dev/sdb2"],"options":["ashift=12"]}}]}}}},"offer_id":"{OFFER}","os_id":"{OS}"}}"#
    );
    let _ = cx(&validate).exchange(
        request,
        Method::Post,
        &format!("{BM}/partitioning-schemas/validate"),
        Some(&body),
        "",
    );
    let wrong = raid("raid_level_5")?;
    let invalid = [&wrong];
    let schema = Schema::object()?
        .with(Schema::DISKS, &disks)?
        .with(Schema::RAIDS, &invalid)?;
    cx(&validate).rejects(
        &bm::ValidatePartitioningSchema::request(&schema, OFFER, OS)?,
        ContractError::Combination,
    );
    let reused = pool(&["/dev/sda1", "/dev/sdb2"])?;
    let pools = [&reused];
    let zfs = Zfs::object()?.with(Zfs::POOLS, &pools)?;
    let schema = Schema::object()?
        .with(Schema::DISKS, &disks)?
        .with(Schema::RAIDS, &raids)?
        .with(Schema::ZFS, &zfs)?;
    cx(&validate).rejects(
        &bm::ValidatePartitioningSchema::request(&schema, OFFER, OS)?,
        Duplicate,
    );
    Ok(())
}
