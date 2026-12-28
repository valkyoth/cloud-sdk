use super::*;
use xmlparser::{ElementEnd, Token, Tokenizer};

const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const LIMIT: usize = 128 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Kind {
    User,
    Group,
}

// The neutral schema admits only a default root namespace. First validate
// the two exact xsi attributes on ACL grantees, retaining each discriminator
// separately. Leave all other markup untouched for the complete C11 parse.
pub(super) fn extract(raw: &str) -> Result<(Text, Vec<Kind>)> {
    if raw.len() > LIMIT {
        return Err(Error::Limit);
    }
    let mut buffer = Build::new(LIMIT);
    let mut cursor = 0;
    let mut kinds = reserve(100)?;
    let mut current = "";
    let mut global = false;
    let mut local_ns = false;
    let mut kind = None;
    let mut root_seen = false;
    for event in Tokenizer::from(raw) {
        match event.map_err(|_| Error::Response)? {
            Token::ElementStart { prefix, local, .. } => {
                if !prefix.is_empty() {
                    return Err(Error::Response);
                }
                current = local.as_str();
                local_ns = false;
                kind = None;
                if current == "AccessControlPolicy" {
                    if root_seen {
                        return Err(Error::Response);
                    }
                    root_seen = true;
                }
            }
            Token::Attribute {
                prefix,
                local,
                value,
                span,
            } if !prefix.is_empty() => {
                match (current, prefix.as_str(), local.as_str(), value.as_str()) {
                    ("AccessControlPolicy", "xmlns", "xsi", XSI) if !global => global = true,
                    ("Grantee", "xmlns", "xsi", XSI) if !local_ns => local_ns = true,
                    ("Grantee", "xsi", "type", "CanonicalUser") if kind.is_none() => {
                        kind = Some(Kind::User)
                    }
                    ("Grantee", "xsi", "type", "Group") if kind.is_none() => {
                        kind = Some(Kind::Group)
                    }
                    _ => return Err(Error::Response),
                }
                buffer.write_str(raw.get(cursor..span.start()).ok_or(Error::Response)?)?;
                cursor = span.end();
            }
            Token::ElementEnd {
                end: ElementEnd::Open | ElementEnd::Empty,
                ..
            } if current == "Grantee" => {
                if (!global && !local_ns) || kinds.len() >= 100 {
                    return Err(Error::Response);
                }
                kinds.push(kind.ok_or(Error::Response)?);
            }
            _ => {}
        }
    }
    buffer.write_str(raw.get(cursor..).ok_or(Error::Response)?)?;
    Ok((buffer.0, kinds))
}

// Only schema-generated Grantee start tokens receive these fixed constants.
// No caller value is interpolated into markup.
pub(super) fn insert(raw: &str, grants: &[Grant]) -> Result<Text> {
    let mut buffer = Build::new(LIMIT);
    let mut cursor = 0;
    let mut grants = grants.iter();
    for event in Tokenizer::from(raw) {
        if let Token::ElementStart { local, span, .. } = event.map_err(|_| Error::Input)?
            && local.as_str() == "Grantee"
        {
            buffer.write_str(raw.get(cursor..span.end()).ok_or(Error::Input)?)?;
            let ty = match &grants.next().ok_or(Error::Input)?.grantee {
                Grantee::User(_) => "CanonicalUser",
                Grantee::AllUsers | Grantee::AuthenticatedUsers => "Group",
            };
            write!(buffer, " xmlns:xsi=\"{XSI}\" xsi:type=\"{ty}\"")?;
            cursor = span.end();
        }
    }
    if grants.next().is_some() {
        return Err(Error::Input);
    }
    buffer.write_str(raw.get(cursor..).ok_or(Error::Input)?)?;
    Ok(buffer.0)
}
