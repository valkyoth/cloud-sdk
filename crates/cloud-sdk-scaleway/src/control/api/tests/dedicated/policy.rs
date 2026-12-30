use super::api::*;
use super::*;
use ContractError::{Combination, Duplicate, Intent as Denied, Limit, Missing, Scope, Value};

fn reject<O: Operation>(
    access: Access,
    req: Record<'_, O>,
    change: Change<'_>,
    err: ContractError,
) {
    let checked = review(access, &req).change(change);
    case(access, &checked).rejects(&req, err);
}

#[test]
fn no_implicit_order_quota_pending_or_different_terms() -> Result<()> {
    for change in [
        Change::Order {
            remaining: 0,
            outstanding: 0,
        },
        Change::Order {
            remaining: 10,
            outstanding: 1,
        },
        Change::ServiceStatus,
    ] {
        reject(
            Access::Phoenix,
            CreateServer::request(11, &[], PROJECT)?,
            change,
            Denied,
        );
    }
    reject(
        Access::Phoenix,
        CreateFailoverIPs::request(11, PROJECT, 0)?,
        ORDER,
        Limit,
    );
    reject(
        Access::Phoenix,
        CreateFailoverIPs::request(11, PROJECT, 3)?,
        ORDER,
        Denied,
    );
    reject(
        Access::Phoenix,
        CreateServer::request(11, &[55, 55], PROJECT)?,
        ORDER,
        Duplicate,
    );
    reject(
        Access::Phoenix,
        CreateServer::request(11, &[55], ORG)?,
        ORDER,
        Scope,
    );
    let req = CreateServer::request(11, &[55], PROJECT)?;
    let checked = review(Access::Phoenix, &req).change(ORDER);
    let valid = case(Access::Phoenix, &checked);
    valid.rejects(&CreateServer::request(11, &[56], PROJECT)?, Denied);
    valid.rejects(
        &CreateServer::request(11, &[55], PROJECT)?.with(CreateServer::DATACENTER_NAME, "DC3")?,
        Denied,
    );
    Case {
        intent: Intent::default().dedicated(&checked),
        ..valid
    }
    .rejects(&req, Denied);
    Case {
        intent: valid.intent.accept_contract(),
        ..valid
    }
    .rejects(&req, Denied);
    valid.rejects(&DeleteService::request(11)?, Denied);
    Ok(())
}

#[test]
fn wrong_server_stale_state_network_widening_and_lockout_fail_before_dispatch() -> Result<()> {
    let ready = current("ready")?;
    let busy = current("busy")?;
    reject(
        Access::Phoenix,
        DeleteServer::request(43)?,
        Change::Release(&ready),
        Scope,
    );
    reject(
        Access::Phoenix,
        DeleteServer::request(42)?,
        Change::Release(&busy),
        Denied,
    );
    reject(
        Access::Phoenix,
        CancelServerInstall::request(42)?,
        Change::CancelInstall(&ready),
        Denied,
    );
    reject(
        Access::Phoenix,
        StartServer::request(42)?,
        Change::Power(&ready),
        Denied,
    );
    reject(
        Access::Phoenix,
        UpdateServer::request(42)?,
        Change::Configure(&ready, None),
        Missing,
    );
    reject(
        Access::Phoenix,
        UpdateServer::request(42)?.with(UpdateServer::ENABLE_IPV6, true)?,
        Change::Configure(&ready, None),
        Denied,
    );
    for ip in ["0.0.0.0", "192.0.2.1/24", "::1", "224.0.0.2", "127.0.0.1"] {
        reject(
            Access::Phoenix,
            StartBMCAccess::request(42, ip)?,
            Change::OpenBmc {
                server: &ready,
                since_install: core::time::Duration::from_secs(3600),
            },
            Value,
        );
    }
    reject(
        Access::Phoenix,
        StartBMCAccess::request(42, "192.0.2.1")?,
        Change::OpenBmc {
            server: &ready,
            since_install: core::time::Duration::from_secs(3599),
        },
        Denied,
    );
    let backup = Change::BackupAccess {
        server: &ready,
        backup_id: 9,
        widen: false,
    };
    reject(
        Access::Phoenix,
        UpdateServerBackup::request(42)?.with(UpdateServerBackup::ACL_ENABLED, false)?,
        backup,
        Denied,
    );
    reject(
        Access::Phoenix,
        UpdateServerBackup::request(42)?.with(UpdateServerBackup::AUTOLOGIN, true)?,
        backup,
        Denied,
    );
    reject(
        Access::Phoenix,
        UpdateServerBackup::request(42)?
            .with(UpdateServerBackup::PASSWORD, sample_password(0).as_str())?,
        backup,
        Value,
    );
    reject(
        Access::Phoenix,
        UpdateServerTags::request(42, &["prod", "prod"])?,
        Change::ReplaceTags(&ready),
        Duplicate,
    );
    reject(
        Access::Phoenix,
        AttachFailoverIPs::request(42, &[])?,
        Change::Attach(&ready),
        Missing,
    );
    reject(
        Access::Phoenix,
        AttachFailoverIPToMacAddress::request(17, "kvm")?
            .with(AttachFailoverIPToMacAddress::MAC, "ff:ff:ff:ff:ff:ff")?,
        Change::Mac,
        Value,
    );
    reject(
        Access::Phoenix,
        UpdateReverse::request(17, "https://wrong.example")?,
        Change::Reverse,
        Value,
    );
    Ok(())
}

#[test]
fn no_disk_reuse_cross_server_assignment_or_underprovisioned_array() -> Result<()> {
    let ready = current("ready")?;
    let change = Change::RebuildRaid(&ready, DISKS);
    for (level, ids, err) in [
        ("raid5", [81, 82], Combination),
        ("raid1", [81, 99], Scope),
        ("raid1", [81, 81], Duplicate),
    ] {
        let group =
            UpdatableRaidArray::object(&ids)?.with(UpdatableRaidArray::RAID_LEVEL, level)?;
        reject(
            Access::Phoenix,
            UpdateRaid::request(42, &[&group])?,
            change,
            err,
        );
    }
    let one =
        UpdatableRaidArray::object(&[81, 82])?.with(UpdatableRaidArray::RAID_LEVEL, "raid1")?;
    reject(
        Access::Phoenix,
        UpdateRaid::request(42, &[&one, &one])?,
        change,
        Duplicate,
    );
    let foreign = [DedicatedDisk {
        server_id: 43,
        id: 81,
        capacity: 4096,
        connector: "SATA0",
    }];
    reject(
        Access::Phoenix,
        UpdateRaid::request(42, &[&one])?,
        Change::RebuildRaid(&ready, &foreign),
        Scope,
    );
    let expected = [&one];
    let request = UpdateRaid::request(42, &expected)?;
    let checked = review(Access::Phoenix, &request).change(change);
    let different =
        UpdatableRaidArray::object(&[81, 82])?.with(UpdatableRaidArray::RAID_LEVEL, "raid0")?;
    case(Access::Phoenix, &checked).rejects(&UpdateRaid::request(42, &[&different])?, Denied);
    Ok(())
}

#[test]
fn install_requires_eligible_os_login_and_feasible_layout() -> Result<()> {
    let ready = current("ready")?;
    let os = system("server")?;
    let approval = Change::Install {
        server: &ready,
        os: &os,
        disks: DISKS,
    };
    reject(
        Access::Phoenix,
        StartRescue::request(42, 3)?,
        Change::Rescue(&ready, &os),
        Denied,
    );
    reject(
        Access::Phoenix,
        InstallServer::request(42, 3, "x")?,
        approval,
        Denied,
    );
    let input = sample_password(16);
    reject(
        Access::Phoenix,
        InstallServer::request(42, 3, "x")?.with(InstallServer::USER_PASSWORD, input.as_str())?,
        approval,
        Combination,
    );
    reject(
        Access::Phoenix,
        InstallServer::request(42, 3, "x")?
            .with(InstallServer::ROOT_PASSWORD, input.as_str())?
            .with(InstallServer::IP_ID, 17)?,
        approval,
        Combination,
    );
    for (point, capacity, err) in [("/../x", 100, Value), ("/", 4097, Limit)] {
        let root = InstallPartition::object()?
            .with(InstallPartition::FILE_SYSTEM, "ext4")?
            .with(InstallPartition::MOUNT_POINT, point)?
            .with(InstallPartition::RAID_LEVEL, "raid1")?
            .with(InstallPartition::CONNECTORS, &["SATA0", "SATA1"])?
            .with(InstallPartition::CAPACITY, capacity)?;
        reject(
            Access::Phoenix,
            InstallServer::request(42, 3, "x")?
                .with(InstallServer::SSH_KEY_IDS, &["key"])?
                .with(InstallServer::PARTITIONS, &[&root])?,
            approval,
            err,
        );
    }
    Ok(())
}

#[test]
fn no_cross_generation_invitation_or_subnet_confusion() -> Result<()> {
    let inv = invites()?;
    reject(
        Access::RpnV1,
        v1::AcceptRpnInvite::request(4)?,
        Change::AcceptInvite(&inv, 4),
        Denied,
    );
    reject(
        Access::RpnV1,
        v1::AcceptRpnInvite::request(4)?,
        Change::RejectInvite(&inv, 9),
        Denied,
    );
    reject(
        Access::RpnV1,
        v1::AddRpnGroupMembers::request(6, &[], &[])?,
        Change::Connect,
        Missing,
    );
    reject(
        Access::RpnV1,
        v1::RpnGroupInvite::request(6, &[23], PROJECT)?,
        Change::Connect,
        Denied,
    );
    reject(
        Access::RpnV2,
        v2::UpdateRpnV2VlanForMembers::request(8, &[3], 3968)?,
        Change::Connect,
        Value,
    );
    reject(
        Access::RpnV2,
        v2::DeleteRpnV2Members::request(8, &[1, 1])?,
        Change::Disconnect,
        Duplicate,
    );
    reject(
        Access::RpnV2,
        v2::EnableRpnV2GroupCompatibility::request(8, 6)?,
        Change::Disconnect,
        Denied,
    );
    reject(
        Access::San,
        san::AddIP::request(70, &[17])?,
        Change::Disconnect,
        Denied,
    );
    let parent = Change::Subnet {
        id: 12,
        network: ok("2001:db8::".parse()),
        prefix: 48,
        remaining: 1,
    };
    for (address, cidr, err) in [
        ("192.0.2.1", 32, Value),
        ("2001:db9::", 56, Scope),
        ("2001:db8::", 64, Scope),
        ("2001:db8::", 48, Scope),
        ("2001:db8::1", 64, Value),
        ("2001:db8::", 129, Value),
    ] {
        reject(
            Access::Ipv6,
            ipv6::CreateIPv6BlockSubnet::request(12, address, cidr)?,
            parent,
            err,
        );
    }
    reject(
        Access::Ipv6,
        ipv6::UpdateIPv6Block::request(12, &["ns.example", "NS.example."])?,
        Change::Delegate,
        Duplicate,
    );
    Ok(())
}

#[test]
fn vps_password_approval_uses_caller_storage_and_never_grants_power() -> Result<()> {
    use virtual_server::{ChangeServerPassword as Reset, ManageServerPower as Power};
    let vps = active_vps()?;
    let first = sample_password(16);
    let other = first.clone();
    assert_ne!(first.as_ptr(), other.as_ptr());
    let expected = Reset::request("vps-42", &first)?;
    let checked = review(Access::Vps, &expected).change(Change::ResetVpsPassword(&vps));
    let cx = case(Access::Vps, &checked);
    cx.rejects(&Reset::request("vps-42", &other)?, Denied);
    cx.rejects(&Power::request("vps-42", "power_off")?, Denied);
    Case {
        intent: Intent::default().experimental().dedicated(&checked),
        ..cx
    }
    .rejects(&expected, Denied);
    reject(
        Access::Vps,
        Reset::request("vps-42", &sample_password(0))?,
        Change::ResetVpsPassword(&vps),
        Value,
    );
    reject(
        Access::Vps,
        Power::request("vps-42", "unknown_action")?,
        Change::PowerVps(&vps),
        Value,
    );
    reject(
        Access::Vps,
        Power::request("vps-42", "power_on")?,
        Change::PowerVps(&vps),
        Denied,
    );
    reject(
        Access::Vps,
        Power::request("vps-43", "reboot")?,
        Change::PowerVps(&vps),
        Scope,
    );
    assert_eq!(format!("{expected:?}"), "Record([redacted])");
    Ok(())
}
