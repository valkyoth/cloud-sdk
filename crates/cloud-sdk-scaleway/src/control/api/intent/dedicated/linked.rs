use super::*;
use core::net::Ipv6Addr;

pub(super) fn read(s: Subject<'_>, key: &str, data: &Value) -> Result<()> {
    match key {
        billing::CanOrder::ID => {
            if data.required("can_order")?.boolean()? {
                for flag in [
                    "quota_ok",
                    "phone_confirmed",
                    "email_confirmed",
                    "user_confirmed",
                    "payment_mode",
                    "billing_ok",
                ] {
                    if !data.required(flag)?.boolean()? {
                        return Err(ContractError::Combination);
                    }
                }
            }
        }
        billing::GetInvoice::ID | billing::GetRefund::ID => {
            let path = if key == billing::GetInvoice::ID {
                "invoice_id"
            } else {
                "refund_id"
            };
            bind(s, data, "id", path)?;
            financial(data)?;
        }
        billing::ListInvoices::ID | billing::ListRefunds::ID => {
            let list = if key == billing::ListInvoices::ID {
                "invoices"
            } else {
                "refunds"
            };
            for entry in page(data, list)? {
                financial(entry)?;
            }
        }
        billing::DownloadInvoice::ID | billing::DownloadRefund::ID => {
            data.required("name")?.with_text(|file| {
                label(file)?;
                if file.len() > 255 || file.contains(['/', '\\', ':']) || matches!(file, "." | "..")
                {
                    return Err(ContractError::Value);
                }
                Ok(())
            })??;
            if !data
                .required("content_type")?
                .with_text(|s| matches!(s, "application/pdf" | "application/octet-stream"))?
                || data.required("content")?.with_text(str::is_empty)?
            {
                return Err(ContractError::Value);
            }
        }
        ipv6::GetIPv6Block::ID => block(data, None)?,
        ipv6::ListIPv6Blocks::ID => {
            let blocks = complete(data, "ipv6_blocks")?;
            unique(blocks, "id")?;
            for item in blocks {
                block(item, None)?;
            }
        }
        ipv6::GetIPv6BlockQuotas::ID => {
            let mut seen = [false; 129];
            for item in complete(data, "quotas")? {
                let key = usize::from(prefix(item)?);
                if core::mem::replace(seen.get_mut(key).ok_or(ContractError::Value)?, true) {
                    return Err(ContractError::Duplicate);
                }
                let quota = validation::unsigned(item.required("quota")?)?;
                if key == 48 && quota > 1 {
                    return Err(ContractError::Value);
                }
            }
        }
        ipv6::ListIPv6BlockSubnetsAvailable::ID => {
            for subnet in complete(data, "subnet_availables")? {
                if !matches!(network(subnet)?.1, 56 | 64) {
                    return Err(ContractError::Value);
                }
            }
        }
        _ => return Err(ContractError::Route),
    }
    Ok(())
}

fn financial(item: &Value) -> Result<()> {
    id(item)?;
    needed(item, "status")?;
    if let (Some(a), Some(b)) = (
        optional(item, "total_with_taxes")?,
        optional(item, "total_without_taxes")?,
    ) {
        a.required("currency_code")?
            .with_text(|code| equal(b.required("currency_code")?, code))??;
    }
    Ok(())
}

fn prefix(item: &Value) -> Result<u8> {
    let n = validation::unsigned(item.required("cidr")?)?;
    if !matches!(n, 48 | 56 | 64) {
        return Err(ContractError::Value);
    }
    u8::try_from(n).map_err(|_| ContractError::Value)
}

pub(super) fn network(item: &Value) -> Result<(Ipv6Addr, u8)> {
    let IpAddr::V6(address) = ip(item.required("address")?)? else {
        return Err(ContractError::Value);
    };
    let length = prefix(item)?;
    if address.to_bits().trailing_zeros() < 128u32.saturating_sub(u32::from(length)) {
        return Err(ContractError::Value);
    }
    Ok((address, length))
}

pub(super) fn block(item: &Value, parent: Option<(Ipv6Addr, u8)>) -> Result<()> {
    id(item)?;
    let (address, length) = network(item)?;
    if let Some((base, len)) = parent
        && (!matches!((len, length), (48, 56) | (56, 64))
            || (base.to_bits() ^ address.to_bits()).leading_zeros() < u32::from(len))
    {
        return Err(ContractError::Scope);
    }
    let names = children(item, "nameservers", 5)?;
    if names.len() == 1 {
        return Err(ContractError::Combination);
    }
    for (i, ns) in names.iter().enumerate() {
        ns.with_text(|name| {
            fabric::nameserver(name)?;
            for other in names.iter().take(i) {
                if other.with_text(|v| fabric::same_dns(name, v))? {
                    return Err(ContractError::Duplicate);
                }
            }
            Ok(())
        })??;
    }
    let subnets = children(item, "subnets", 256)?;
    unique(subnets, "id")?;
    for child in subnets {
        if id(child)? == id(item)? {
            return Err(ContractError::Duplicate);
        }
        block(child, Some((address, length)))?;
    }
    Ok(())
}
