use super::*;

pub(super) fn private(value: &str) -> Result<Ipv4Addr> {
    let ip = ipv4(value)?;
    if !ip.is_private() {
        return Err(ContractError::Value);
    }
    Ok(ip)
}

fn port(n: i128) -> Result<u16> {
    u16::try_from(n)
        .ok()
        .filter(|n| *n != 0)
        .ok_or(ContractError::Value)
}

fn protocol(name: &str) -> Result<u8> {
    match name {
        "tcp" => Ok(1),
        "udp" => Ok(2),
        "both" => Ok(3),
        _ => Err(ContractError::Value),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Rule {
    public: u16,
    private: u16,
    ip: Ipv4Addr,
    protocols: u8,
}

impl Rule {
    fn request(fields: &[Assigned<'_>]) -> Result<Self> {
        let field = |key| input::find(fields, Location::Body, key).ok_or(ContractError::Missing);
        Ok(Self {
            public: port(field("public_port")?.integer()?)?,
            private: port(field("private_port")?.integer()?)?,
            ip: private(field("private_ip")?.text()?)?,
            protocols: protocol(field("protocol")?.text()?)?,
        })
    }

    fn nested(value: &Part<'_>) -> Result<Self> {
        let Part::Object(fields) = value else {
            return Err(ContractError::Value);
        };
        Self::request(fields)
    }

    fn response(value: &Value) -> Result<Self> {
        Ok(Self {
            public: port(i128::from(value.required("public_port")?.unsigned()?))?,
            private: port(i128::from(value.required("private_port")?.unsigned()?))?,
            ip: value.required("private_ip")?.with_text(private)??,
            protocols: value.required("protocol")?.with_text(protocol)??,
        })
    }

    fn conflicts(self, other: Self) -> bool {
        self.public == other.public && self.protocols & other.protocols != 0
    }
}

pub(super) fn request(s: Subject<'_>, op: &str, review: GatewayReview<'_>) -> Result<()> {
    let listener = review.listener.ok_or(ContractError::Intent)?;
    if let Some(port) = listener
        && port != 61000
        && !(1024..=59999).contains(&port)
    {
        return Err(ContractError::Value);
    }
    if op == "SetPatRules" {
        let Some(Part::Array(rules)) = s.get("pat_rules") else {
            return Err(ContractError::Missing);
        };
        if rules.len() > 256 {
            return Err(ContractError::Limit);
        }
        for (i, rule) in rules.iter().enumerate() {
            let rule = Rule::nested(rule)?;
            if listener == Some(rule.public) {
                return Err(ContractError::Combination);
            }
            for other in rules.iter().take(i) {
                if rule.conflicts(Rule::nested(other)?) {
                    return Err(ContractError::Combination);
                }
            }
        }
        return Ok(());
    }
    if let Some(p) = s.get("public_port")
        && listener == Some(port(p.integer()?)?)
    {
        return Err(ContractError::Combination);
    }
    if let Some(p) = s.get("private_port") {
        port(p.integer()?)?;
    }
    if let Some(ip) = s.get("private_ip") {
        private(ip.text()?)?;
    }
    if let Some(p) = s.get("protocol") {
        protocol(p.text()?)?;
    }
    Ok(())
}

pub(super) fn check(s: Subject<'_>, op: &str, data: &Value) -> Result<()> {
    let rules = if matches!(op, "ListPatRules" | "SetPatRules") {
        data.required("pat_rules")?.array()?
    } else {
        core::slice::from_ref(data)
    };
    if rules.len() > 256 {
        return Err(ContractError::Limit);
    }
    let replacement = match s.get("pat_rules") {
        Some(Part::Array(sent)) if sent.len() == rules.len() => Some(sent),
        None => None,
        _ => return Err(ContractError::Combination),
    };
    for (index, item) in rules.iter().enumerate() {
        result::resource(s, item, "pat-rules", "pat_rule_id")?;
        let gateway = item.required("gateway_id")?;
        selected(s, "gateway_ids", item, "gateway_id")?;
        selected(s, "gateway_id", item, "gateway_id")?;
        selected(s, "private_ips", item, "private_ip")?;
        let actual = Rule::response(item)?;
        if let Some(sent) = replacement {
            if !sent
                .iter()
                .any(|value| Rule::nested(value).is_ok_and(|v| v == actual))
            {
                return Err(ContractError::Scope);
            }
        } else {
            for field in ["public_port", "private_port", "private_ip", "protocol"] {
                selected(s, field, item, field)?;
            }
        }
        for earlier in rules.iter().take(index) {
            let previous = earlier.required("gateway_id")?;
            if gateway.with_text(|id| equal(previous, id).is_ok())?
                && actual.conflicts(Rule::response(earlier)?)
            {
                return Err(ContractError::Combination);
            }
        }
    }
    Ok(())
}
