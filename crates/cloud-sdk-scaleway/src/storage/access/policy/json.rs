//! Only maps, lists and strings occur in the admitted language. A Value
//! deserializer would silently overwrite repeated (including escaped) keys.
use super::*;
use core::fmt;
use serde::de::{DeserializeSeed, Deserializer, Error as _, MapAccess, SeqAccess, Visitor};

pub(super) enum Json {
    String(Text),
    Array(Vec<Json>),
    Object(Map),
}

pub(super) struct Map(pub Vec<(Text, Json)>);

impl Map {
    pub fn take(&mut self, key: &str) -> Option<Json> {
        let i = self.0.iter().position(|(k, _)| k.as_str() == key)?;
        Some(self.0.swap_remove(i).1)
    }

    pub fn field(&mut self, key: &str) -> Result<Json> {
        self.take(key).ok_or(Error::Response)
    }

    pub fn end(self) -> Result<()> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Error::Unsupported)
        }
    }
}

impl Json {
    pub fn object(self) -> Result<Map> {
        if let Self::Object(m) = self {
            Ok(m)
        } else {
            Err(Error::Response)
        }
    }

    pub fn text(self) -> Result<Text> {
        if let Self::String(s) = self {
            Ok(s)
        } else {
            Err(Error::Response)
        }
    }

    pub fn array(self) -> Result<Vec<Self>> {
        if let Self::Array(list) = self {
            Ok(list)
        } else {
            Err(Error::Response)
        }
    }

    pub fn strings<T>(self, f: impl Fn(Text) -> Result<T>) -> Result<Vec<T>> {
        let mut out = reserve(match &self {
            Self::Array(list) => list.len(),
            _ => 1,
        })?;
        match self {
            Self::String(t) => out.push(f(t)?),
            Self::Array(list) => {
                for v in list {
                    out.push(f(v.text()?)?);
                }
            }
            Self::Object(_) => return Err(Error::Response),
        }
        Ok(out)
    }
}

#[derive(Clone, Copy)]
struct Depth(u8);

impl<'de> DeserializeSeed<'de> for Depth {
    type Value = Json;

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> core::result::Result<Json, D::Error> {
        if self.0 > 8 {
            return Err(D::Error::custom("policy depth"));
        }
        d.deserialize_any(Self(self.0.saturating_add(1)))
    }
}

impl<'de> Visitor<'de> for Depth {
    type Value = Json;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("bounded policy object, list or string")
    }

    fn visit_str<E: serde::de::Error>(self, s: &str) -> core::result::Result<Json, E> {
        Ok(Json::String(Text::copy(s).map_err(E::custom)?))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> core::result::Result<Json, A::Error> {
        let mut v = Vec::new();
        while let Some(item) = seq.next_element_seed(self)? {
            if v.len() == 100 {
                return Err(A::Error::custom("policy list"));
            }
            v.try_reserve(1).map_err(A::Error::custom)?;
            v.push(item);
        }
        if v.is_empty() {
            return Err(A::Error::custom("empty policy list"));
        }
        Ok(Json::Array(v))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> core::result::Result<Json, A::Error> {
        let mut v = Vec::<(Text, Json)>::new();
        while let Some(key) = map.next_key_seed(self)? {
            let k = key.text().map_err(A::Error::custom)?;
            if v.len() >= 32 || k.as_str().len() > 64 || v.iter().any(|(s, _)| s == &k) {
                return Err(A::Error::custom("duplicate or excessive policy field"));
            }
            v.try_reserve(1).map_err(A::Error::custom)?;
            v.push((k, map.next_value_seed(self)?));
        }
        if v.is_empty() {
            return Err(A::Error::custom("empty policy object"));
        }
        Ok(Json::Object(Map(v)))
    }
}

fn parse(body: &[u8]) -> Result<Map> {
    let mut de = serde_json::Deserializer::from_slice(body);
    let value = Depth(0).deserialize(&mut de).map_err(|_| Error::Response)?;
    de.end().map_err(|_| Error::Response)?;
    value.object()
}

pub(super) fn document(body: &[u8]) -> Result<Map> {
    if body.len() > LIMIT * 2 {
        return Err(Error::Limit);
    }
    let mut doc = parse(body)?;
    // The pinned CLI example wraps the JSON policy as a single string.
    if let Some(policy) = doc.take("Policy") {
        doc.end()?;
        let source = policy.text()?;
        if source.as_str().len() > LIMIT {
            return Err(Error::Limit);
        }
        parse(source.as_str().as_bytes())
    } else if body.len() <= LIMIT {
        Ok(doc)
    } else {
        Err(Error::Limit)
    }
}
