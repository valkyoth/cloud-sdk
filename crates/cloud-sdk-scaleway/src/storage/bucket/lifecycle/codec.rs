use super::*;
use crate::wire::xml::{
    Field as F,
    Occurs::{OneOrMore, Optional, Repeated},
};
use xml::{Node, opt};

const WHEN: &[F<'_>] = &[opt("Days"), opt("Date"), F::text("StorageClass")];
const CONFIG: F<'_> = F::record(
    "LifecycleConfiguration",
    &[F::record(
        "Rule",
        &[
            opt("ID"),
            F::text("Status"),
            F::record(
                "Filter",
                &[
                    opt("Prefix"),
                    F::record("Tag", tags::PAIR).occurs(Optional),
                    F::record(
                        "And",
                        &[
                            opt("Prefix"),
                            F::record("Tag", tags::PAIR).occurs(OneOrMore),
                        ],
                    )
                    .occurs(Optional),
                ],
            ),
            F::record(
                "Expiration",
                &[opt("Days"), opt("Date"), opt("ExpiredObjectDeleteMarker")],
            )
            .occurs(Optional),
            F::record("Transition", WHEN).occurs(Repeated),
            F::record(
                "NoncurrentVersionTransition",
                &[
                    F::text("NoncurrentDays"),
                    opt("NewerNoncurrentVersions"),
                    F::text("StorageClass"),
                ],
            )
            .occurs(Repeated),
            F::record(
                "NoncurrentVersionExpiration",
                &[F::text("NoncurrentDays"), opt("NewerNoncurrentVersions")],
            )
            .occurs(Optional),
            F::record(
                "AbortIncompleteMultipartUpload",
                &[F::text("DaysAfterInitiation")],
            )
            .occurs(Optional),
        ],
    )
    .occurs(OneOrMore)],
);

fn tier(t: Tier) -> &'static str {
    match t {
        Tier::OneZone => "ONEZONE_IA",
        Tier::Glacier => "GLACIER",
    }
}

fn time(doc: &mut Document, t: Timing) -> Result<()> {
    match t {
        Timing::Days(d) => doc.number("Days", d),
        Timing::Date(v) => doc.leaf("Date", v.encode()?.as_str()),
    }
}

fn noncurrent(doc: &mut Document, n: Noncurrent) -> Result<()> {
    doc.number("NoncurrentDays", n.days)?;
    if let Some(v) = n.keep {
        doc.number("NewerNoncurrentVersions", u32::from(v))?;
    }
    Ok(())
}

pub(super) fn encode(rules: &[LifecycleRule]) -> Result<Text> {
    validate::rules(rules)?;
    let mut doc = Document::new("LifecycleConfiguration")?;
    for r in rules {
        doc.start("Rule")?;
        if let Some(id) = &r.id {
            doc.leaf("ID", id.as_str())?;
        }
        doc.start("Filter")?;
        let f = &r.filter;
        let and = f.tags.len() > 1 || !f.tags.is_empty() && f.prefix.is_some();
        if and {
            doc.start("And")?;
        }
        if let Some(p) = &f.prefix {
            doc.leaf("Prefix", p.as_str())?;
        }
        tags::write(&mut doc, &f.tags)?;
        if and {
            doc.end()?;
        }
        doc.end()?;
        doc.leaf("Status", if r.enabled { "Enabled" } else { "Disabled" })?;
        for t in &r.transitions {
            doc.start("Transition")?;
            time(&mut doc, t.at)?;
            doc.leaf("StorageClass", tier(t.tier))?;
            doc.end()?;
        }
        if let Some(e) = r.expiration {
            doc.start("Expiration")?;
            match e {
                Expiration::At(t) => time(&mut doc, t)?,
                Expiration::DeleteMarker => doc.leaf("ExpiredObjectDeleteMarker", "true")?,
            }
            doc.end()?;
        }
        for t in &r.noncurrent_transitions {
            doc.start("NoncurrentVersionTransition")?;
            noncurrent(&mut doc, t.after)?;
            doc.leaf("StorageClass", tier(t.tier))?;
            doc.end()?;
        }
        if let Some(n) = r.noncurrent_expiration {
            doc.start("NoncurrentVersionExpiration")?;
            noncurrent(&mut doc, n)?;
            doc.end()?;
        }
        if let Some(d) = r.abort_after_days {
            doc.start("AbortIncompleteMultipartUpload")?;
            doc.number("DaysAfterInitiation", d)?;
            doc.end()?;
        }
        doc.end()?;
    }
    doc.finish(CONFIG)
}

fn parse_time(node: Node<'_, '_>) -> Result<Timing> {
    match (node.single("Days")?, node.single("Date")?) {
        (Some(d), None) => Ok(Timing::Days(xml::number(d)?)),
        (None, Some(t)) => Ok(Timing::Date(Timestamp::parse(xml::value(t)?.as_str())?)),
        _ => Err(Error::Response),
    }
}

fn parse_noncurrent(node: Node<'_, '_>) -> Result<Noncurrent> {
    Ok(Noncurrent {
        days: xml::number(xml::child(node, "NoncurrentDays")?)?,
        keep: node
            .single("NewerNoncurrentVersions")?
            .map(xml::number)
            .transpose()?,
    })
}

fn parse_tier(node: Node<'_, '_>) -> Result<Tier> {
    match xml::required(node, "StorageClass")?.as_str() {
        "ONEZONE_IA" => Ok(Tier::OneZone),
        "GLACIER" => Ok(Tier::Glacier),
        _ => Err(Error::Response),
    }
}

fn expiry(node: Node<'_, '_>) -> Result<Expiration> {
    if let Some(m) = node.single("ExpiredObjectDeleteMarker")? {
        if node.children().count() != 1 || xml::value(m)?.as_str() != "true" {
            return Err(Error::Response);
        }
        Ok(Expiration::DeleteMarker)
    } else {
        Ok(Expiration::At(parse_time(node)?))
    }
}

fn rule(n: Node<'_, '_>) -> Result<LifecycleRule> {
    let f = xml::child(n, "Filter")?;
    let children = f.children().count();
    let f = match f.single("And")? {
        Some(and) if children == 1 && and.children().count() > 1 => and,
        None if children <= 1 => f,
        _ => return Err(Error::Response),
    };
    Ok(LifecycleRule {
        id: xml::optional(n, "ID")?,
        enabled: match xml::required(n, "Status")?.as_str() {
            "Enabled" => true,
            "Disabled" => false,
            _ => return Err(Error::Response),
        },
        filter: Filter {
            prefix: xml::optional(f, "Prefix")?,
            tags: xml::many(f, "Tag", 10, tags::read)?,
        },
        transitions: xml::many(n, "Transition", 2, |t| {
            Ok(Transition {
                tier: parse_tier(t)?,
                at: parse_time(t)?,
            })
        })?,
        expiration: n.single("Expiration")?.map(expiry).transpose()?,
        noncurrent_transitions: xml::many(n, "NoncurrentVersionTransition", 2, |t| {
            Ok(NoncurrentTransition {
                tier: parse_tier(t)?,
                after: parse_noncurrent(t)?,
            })
        })?,
        noncurrent_expiration: n
            .single("NoncurrentVersionExpiration")?
            .map(parse_noncurrent)
            .transpose()?,
        abort_after_days: n
            .single("AbortIncompleteMultipartUpload")?
            .map(|a| xml::number(xml::child(a, "DaysAfterInitiation")?))
            .transpose()?,
    })
}

pub(super) fn decode(body: &[u8]) -> Result<Vec<LifecycleRule>> {
    xml::document(body, CONFIG, |root| {
        let rules = xml::many(root, "Rule", 1000, rule)?;
        validate::rules(&rules).map_err(|_| Error::Response)?;
        Ok(rules)
    })
}
