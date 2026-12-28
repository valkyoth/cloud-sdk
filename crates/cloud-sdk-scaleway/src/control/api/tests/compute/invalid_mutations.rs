use super::*;
use crate::control::execute::{Delivery, Resolution};
use ContractError::{Combination, Duplicate, Intent as NoIntent, Missing, Scope, Value as Invalid};
use v1::*;

#[test]
fn abandoned_dispatch_is_uncertain_even_before_the_first_poll() -> Result<()> {
    for local in [false, true] {
        let evidence = review::<ServerAction>(&[ID]).action("poweron").server(
            ServerPower::Stopped,
            false,
            false,
        );
        let cx = write(&evidence);
        let request = ServerAction::request(ID, "poweron")?;
        let client = cx.client::<ServerAction>(&[]);
        let prepared = client.prepare(&request, cx.intent)?;
        let mut storage = PlanStorage::new();
        for wrong in [
            Risk::Read,
            Risk::Mutation,
            Risk::BillableMutation,
            Risk::Destructive,
        ] {
            assert!(prepared.review(decision(wrong), &mut storage).is_err());
        }
        for remote in [
            RemoteState::NoChange,
            RemoteState::Unchecked,
            RemoteState::Unsatisfied,
        ] {
            let Decision::Confirm {
                approval,
                context,
                validity,
                ..
            } = decision(ServerAction::RISK)
            else {
                return Err(NoIntent);
            };
            assert!(
                prepared
                    .review(
                        Decision::Confirm {
                            approval,
                            context,
                            validity,
                            remote
                        },
                        &mut storage
                    )
                    .is_err()
            );
        }
        let mut reviewed = ok(prepared.review(decision(ServerAction::RISK), &mut storage));
        let mut run = ok(reviewed.authorize(CLOCK()));
        let mut body = [1; 1024];
        let mut headers = [1; 512];
        if local {
            drop(run.execute_local_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        } else {
            drop(run.execute_async(&client, &CLOCK, WALL, &mut body, &mut headers));
        }
        assert!(body.iter().chain(&headers).all(|b| *b == 0));
        assert_eq!(
            run.delivery(),
            Delivery::Failed(DeliveryPhase::PossiblySent)
        );
        ok(run.reconcile(Resolution::Partial));
        assert_eq!(run.delivery(), Delivery::Reconciled(Resolution::Partial));
        assert!(
            run.execute_blocking(&client, &CLOCK, WALL, &mut body, &mut headers)
                .is_err()
        );
        assert!(client.transport.is_complete());
    }
    Ok(())
}

#[test]
fn review_binding_cannot_be_retargeted_or_reused_for_account_actions() -> Result<()> {
    let patch = UpdateImage::request(ID)?.with(UpdateImage::NAME, "next")?;
    for wrong in [
        ComputeIntent::for_operation::<UpdateImage>(org(), Zone::FrPar1, &[ID]),
        ComputeIntent::for_operation::<UpdateImage>(project(), Zone::NlAms1, &[ID]),
        review::<UpdateImage>(&[]),
        review::<UpdateImage>(&[ID, OTHER]),
        review::<SetImage>(&[ID]),
        ComputeIntent::default(),
    ] {
        write(&wrong).rejects(&patch, NoIntent);
    }
    let right = review::<UpdateImage>(&[ID]);
    Case {
        intent: Intent::default().compute(&right).accept_contract(),
        ..case()
    }
    .rejects(&patch, NoIntent);
    write(&right).rejects(&UpdateImage::request(ID)?, Missing);
    let change = UpdateServer::request(ID)?.with(UpdateServer::COMMERCIAL_TYPE, "GP1-M")?;
    for (state, in_group) in [(ServerPower::Stopped, true), (ServerPower::Running, false)] {
        write(
            &review::<UpdateServer>(&[ID])
                .server(state, false, in_group)
                .effects(&[ComputeEffect::Resize]),
        )
        .rejects(&change, NoIntent);
    }
    write(&review::<UpdateServer>(&[ID])).rejects(
        &UpdateServer::request(ID)?.with(UpdateServer::PROTECTED, false)?,
        NoIntent,
    );
    write(&review::<UpdateServer>(&[ID])).rejects(
        &UpdateServer::request(ID)?.with_null(UpdateServer::PLACEMENT_GROUP)?,
        NoIntent,
    );
    Ok(())
}

#[test]
fn disk_slots_attachment_conflicts_and_nested_ownership_are_checked() -> Result<()> {
    let evidence = review::<CreateServer>(&[]);
    let cx = write(&evidence);
    let make = || CreateServer::request("srv", "DEV1-S")?.with(CreateServer::PROJECT, PROJECT);
    let disk = || VolumeServerTemplate::object()?.with(VolumeServerTemplate::ID, OTHER);
    let existing = disk()?;
    let mixed = disk()?.with(VolumeServerTemplate::SIZE, 1024)?;
    let foreign = disk()?.with(VolumeServerTemplate::PROJECT, OTHER)?;
    let first = disk()?.with(VolumeServerTemplate::BOOT, true)?;
    let second = VolumeServerTemplate::object()?
        .with(VolumeServerTemplate::ID, ID)?
        .with(VolumeServerTemplate::BOOT, true)?;
    cx.rejects(&make()?, Missing);
    cx.rejects(
        &make()?.with(CreateServer::VOLUMES, &[("1", &existing)])?,
        Invalid,
    );
    cx.rejects(
        &make()?.with(CreateServer::VOLUMES, &[("0", &foreign)])?,
        Scope,
    );
    cx.rejects(
        &make()?.with(CreateServer::VOLUMES, &[("0", &mixed)])?,
        Combination,
    );
    cx.rejects(
        &make()?.with(CreateServer::VOLUMES, &[("0", &existing), ("1", &existing)])?,
        Duplicate,
    );
    cx.rejects(
        &make()?.with(CreateServer::VOLUMES, &[("0", &first), ("1", &second)])?,
        Combination,
    );
    cx.rejects(
        &make()?
            .with(CreateServer::IMAGE, "ubuntu_noble")?
            .with(CreateServer::PUBLIC_IP, ID)?
            .with(CreateServer::PUBLIC_IPS, &[OTHER])?,
        Combination,
    );
    Ok(())
}

#[test]
fn widening_an_existing_rule_requires_intent_and_valid_port_semantics() -> Result<()> {
    let evidence =
        review::<CreateSecurityGroupRule>(&[ID]).effects(&[ComputeEffect::NetworkPolicy]);
    let cx = write(&evidence);
    cx.rejects(
        &CreateSecurityGroupRule::request(ID, "TCP", "inbound", "accept", "192.0.2.1/33")?,
        Invalid,
    );
    cx.rejects(
        &CreateSecurityGroupRule::request(ID, "ANY", "inbound", "accept", "0.0.0.0/0")?
            .with(CreateSecurityGroupRule::DEST_PORT_FROM, 443)?,
        Combination,
    );
    cx.rejects(
        &CreateSecurityGroupRule::request(ID, "UDP", "inbound", "accept", "::/0")?
            .with(CreateSecurityGroupRule::DEST_PORT_FROM, 100)?
            .with(CreateSecurityGroupRule::DEST_PORT_TO, 99)?,
        Combination,
    );
    write(&review::<DeleteSecurityGroupRule>(&[ID, OTHER]))
        .rejects(&DeleteSecurityGroupRule::request(ID, OTHER)?, NoIntent);
    Ok(())
}
