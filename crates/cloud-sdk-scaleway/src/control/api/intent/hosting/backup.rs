use super::*;
use backups::{
    Backup as B, BackupItem as Item, BackupItemGroup as Group, ListBackupItemsResponse as Items,
};

const GROUP_LIMIT: usize = 16;
const ITEM_LIMIT: usize = 512;

pub(super) fn request(s: Subject<'_>, op: &str, v: &HostingReview<'_>) -> Result<()> {
    match (op, v.change) {
        (backups::ListBackups::ID | backups::ListRecentProgresses::ID, Change::Observe) => Ok(()),
        (backups::GetBackup::ID | backups::ListBackupItems::ID, Change::Backup(id)) => {
            identifier(id)?;
            confirm(id == required(s, "backup_id")?)
        }
        (backups::GetProgress::ID, Change::Progress(id)) => {
            identifier(id)?;
            confirm(id == required(s, "progress_id")?)
        }
        (backups::RestoreBackup::ID | backups::RestoreBackupItems::ID, Change::Restore(r)) => {
            v.unprotected()?;
            if required(s, "hosting_id")? != r.hosting {
                return Err(ContractError::Scope);
            }
            let platform = v.plan()?.get(api::Hosting::PLATFORM)?.required()?;
            let panel = platform.get(api::Platform::CONTROL_PANEL)?.required()?;
            confirm(
                panel
                    .get(api::PlatformControlPanel::NAME)?
                    .required()?
                    .inspect(|p| matches!(p, "cpanel" | "wordpress"))?,
            )?;
            let backup = r.snapshot;
            expect(backup.get(B::ID)?, r.id)?;
            expect(backup.get(B::STATUS)?, "active")?;
            let size = backup.get(B::SIZE)?.required()?;
            let available = backup.get(B::TOTAL_ITEMS)?.required()?;
            confirm(available > 0 && size > 0)?;
            match (op, r.items) {
                (backups::RestoreBackup::ID, None) => {
                    confirm(required(s, "backup_id")? == r.id)?;
                    if size > r.max_bytes {
                        return Err(ContractError::Limit);
                    }
                    Ok(())
                }
                (backups::RestoreBackupItems::ID, Some((selected, inventory))) => {
                    selection(s, "item_ids", Some(selected), identifier)?;
                    let groups = inventory.get(Items::GROUPS)?.required()?;
                    let mut count = 0u32;
                    let mut found = 0usize;
                    let mut bytes = 0u64;
                    for group in groups.iter() {
                        for item in group?.get(Group::ITEMS)?.required()?.iter() {
                            let item = item?;
                            count = count.checked_add(1).ok_or(ContractError::Limit)?;
                            if item
                                .get(Item::ID)?
                                .required()?
                                .inspect(|id| selected.contains(&id))?
                            {
                                expect(item.get(Item::STATUS)?, "active")?;
                                confirm(item.get(Item::TYPE_)?.required()?.inspect(|v| {
                                    matches!(
                                        v,
                                        "web"
                                            | "mail"
                                            | "db"
                                            | "db_user"
                                            | "ftp_user"
                                            | "dns_zone"
                                            | "cron_job"
                                            | "ssl_certificate"
                                    )
                                })?)?;
                                found = found.checked_add(1).ok_or(ContractError::Limit)?;
                                bytes = bytes
                                    .checked_add(item.get(Item::SIZE)?.required()?)
                                    .ok_or(ContractError::Limit)?;
                            }
                        }
                    }
                    if count != available || found != selected.len() {
                        return Err(ContractError::Scope);
                    }
                    if bytes > r.max_bytes {
                        return Err(ContractError::Limit);
                    }
                    Ok(())
                }
                _ => Err(ContractError::Intent),
            }
        }
        _ => Err(ContractError::Intent),
    }
}

fn snapshot(s: Subject<'_>, item: &Value) -> Result<()> {
    context(s, item)?;
    let id = item.required("id")?;
    id.with_text(identifier)??;
    if let Some(expected) = s.path("backup_id") {
        echo(id, expected)?;
    }
    item.required("total_items")?.unsigned()?;
    unsigned(item.required("size")?)?;
    item.required("status")?.with_text(identifier)?
}

fn item_name(value: &str) -> Result<()> {
    label(value, 255)?;
    if value.contains(['\\', '%', ':']) || value.split('/').any(|p| matches!(p, "" | "." | "..")) {
        return Err(ContractError::Value);
    }
    Ok(())
}

fn groups(s: Subject<'_>, rows: &[Value]) -> Result<()> {
    unique(rows, "type", GROUP_LIMIT)?;
    let mut total = 0usize;
    for (index, group) in rows.iter().enumerate() {
        let kind = group.required("type")?;
        kind.with_text(identifier)??;
        let items = group.required("items")?.array()?;
        total = total.checked_add(items.len()).ok_or(ContractError::Limit)?;
        if total > ITEM_LIMIT {
            return Err(ContractError::Limit);
        }
        unique(items, "id", ITEM_LIMIT)?;
        for item in items {
            context(s, item)?;
            if let (Some(expected), Some(parent)) = (s.get("backup_id"), item.get("backup_id")?) {
                echo(parent, expected)?;
            }
            item.required("name")?.with_text(item_name)??;
            item.required("status")?.with_text(identifier)??;
            kind.with_text(|name| equal(item.required("type")?, name))??;
            unsigned(item.required("size")?)?;
            item.required("id")?.with_text(|id| {
                identifier(id)?;
                for older in rows.iter().take(index) {
                    for prior in older.required("items")?.array()? {
                        if prior.required("id")?.with_text(|v| v == id)? {
                            return Err(ContractError::Duplicate);
                        }
                    }
                }
                Ok(())
            })??;
        }
    }
    Ok(())
}

/// A progress observation is not permission to retry a restore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HostingProgress {
    /// Pending or processing.
    Running,
    /// The provider reports completion and 100 percent.
    Completed,
    /// Partial completion; inspect affected items before taking further action.
    Partial,
    /// Failed, aborted or never finished.
    Failed,
    /// Unrecognized status. Terminal success must not be inferred.
    Unknown,
}

fn state(status: &str, percent: u64) -> Result<HostingProgress> {
    identifier(status)?;
    if percent > 100 || status == "completed" && percent != 100 {
        return Err(ContractError::Value);
    }
    Ok(match status {
        "pending" | "processing" => HostingProgress::Running,
        "completed" => HostingProgress::Completed,
        "partially_completed" => HostingProgress::Partial,
        "failed" | "aborted" | "never_finished" => HostingProgress::Failed,
        _ => HostingProgress::Unknown,
    })
}

impl View<'_, backups::Progress> {
    /// Inspect a scoped restore result. Bound any additional polling yourself.
    pub fn hosting_progress(&self) -> Result<HostingProgress> {
        let percent = self.get(backups::Progress::PERCENTAGE)?.required()?;
        self.get(backups::Progress::STATUS)?
            .required()?
            .inspect(|s| state(s, percent))?
    }
}

fn progress(s: Subject<'_>, item: &Value) -> Result<()> {
    context(s, item)?;
    item.required("id")?.with_text(identifier)??;
    let percent = unsigned(item.required("percentage")?)?;
    item.required("status")?
        .with_text(|v| state(v, percent))??;
    if let Some(expected) = s.path("progress_id") {
        echo(item.required("id")?, expected)?;
        if let Some(items) = item.get("backup_item_groups")? {
            groups(s, items.array()?)?;
        }
    } else {
        unsigned(item.required("backup_items_count")?)?;
    }
    Ok(())
}

pub(super) fn response(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    if let (Some(expected), Some(parent)) = (s.get("backup_id"), data.get("backup_id")?) {
        echo(parent, expected)?;
    }
    match op {
        backups::ListBackups::ID => {
            let rows = data.required("backups")?.array()?;
            unique(rows, "id", 100)?;
            for item in rows {
                snapshot(s, item)?;
            }
        }
        backups::GetBackup::ID => return snapshot(s, data),
        backups::ListBackupItems::ID => {
            let rows = data.required("groups")?.array()?;
            if usize::try_from(unsigned(data.required("total_count")?)?).ok() != Some(rows.len()) {
                return Err(ContractError::Value);
            }
            groups(s, rows)?;
        }
        backups::ListRecentProgresses::ID => {
            let rows = data.required("progresses")?.array()?;
            unique(rows, "id", 100)?;
            for item in rows {
                progress(s, item)?;
            }
        }
        backups::GetProgress::ID => return progress(s, data),
        backups::RestoreBackup::ID | backups::RestoreBackupItems::ID => {
            data.required("progress_id")?.with_text(identifier)??
        }
        _ => return Err(ContractError::Route),
    }
    Ok(())
}
