use super::*;
use crate::wire::{json::Kind, scalar::Timestamp};
use cloud_sdk::buffer::SnapshotEncoder;

/// An exact two-item measurement from a Scaleway time series. Only responses
/// explicitly declaring the tuple expose this type.
#[derive(Clone, Copy)]
pub struct Measurement<'a> {
    time: Timestamp,
    sample: Observed<'a>,
}

impl<'a> Measurement<'a> {
    pub(super) fn read(value: &'a Value) -> Result<Self> {
        let [time, sample] = value.array()? else {
            return Err(ContractError::Value);
        };
        let time = time.with_text(Timestamp::parse)??;
        if !sample.with_number(|text| text.parse::<f64>().is_ok_and(f64::is_finite))? {
            return Err(ContractError::Value);
        }
        Ok(Self {
            time,
            sample: Observed::decimal(sample)?,
        })
    }

    /// The validated observation instant.
    #[must_use]
    pub const fn timestamp(&self) -> Timestamp {
        self.time
    }

    /// The original number, without rounding it to a floating-point type.
    #[must_use]
    pub const fn sample(&self) -> Observed<'a> {
        self.sample
    }
}

impl fmt::Debug for Measurement<'_> {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Measurement([redacted])")
    }
}

// Only stored JSON values can be re-encoded. In particular a caller cannot
// inject a JSON fragment, supply a custom writer or bypass the document limits.
pub(super) fn encode(value: &Value, out: &mut SnapshotEncoder<'_, ContractError>) -> Result<()> {
    match value.kind() {
        Kind::Null => out.string("null"),
        Kind::Boolean => out.string(if value.boolean()? { "true" } else { "false" }),
        Kind::Number => value.with_number(|s| out.string(s))?,
        Kind::Text => value.with_text(|s| out.json_string(s))?,
        Kind::Array => {
            out.byte(b'[')?;
            for (index, item) in value.array()?.iter().enumerate() {
                if index != 0 {
                    out.byte(b',')?;
                }
                encode(item, out)?;
            }
            out.byte(b']')
        }
        Kind::Object => {
            out.byte(b'{')?;
            let mut first = true;
            output::visit(value, |name, item| {
                if !first {
                    out.byte(b',')?;
                }
                first = false;
                out.json_string(name)?;
                out.byte(b':')?;
                encode(item, out)
            })?;
            out.byte(b'}')
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::json::decode;
    use cloud_sdk::buffer::encode_snapshot_bounded;

    #[test]
    fn exact_metric_tuple_checks_order_time_cardinality_and_finite_values() -> Result<()> {
        let raw = br#"["2026-01-01T00:00:00Z",1.002e-3]"#;
        let parsed = decode(raw, 512)?;
        let point = Measurement::read(&parsed)?;
        assert_eq!(point.timestamp(), Timestamp::parse("2026-01-01T00:00:00Z")?);
        assert!(point.sample().inspect(|s| s == "1.002e-3")?);
        for bad in [
            r#"["2026-01-01T00:00:00Z"]"#,
            r#"["2026-01-01T00:00:00Z",0,1]"#,
            r#"[1,"2026-01-01T00:00:00Z"]"#,
            r#"["2026-01-01T00:00:00Z","1"]"#,
            r#"["2026-01-01T00:00:00Z",1e999]"#,
            r#"["2026-02-31T00:00:00Z",1]"#,
            r#"{"date":"2026-01-01T00:00:00Z","value":2}"#,
        ] {
            assert!(
                decode(bad.as_bytes(), 512)
                    .map_err(ContractError::from)
                    .and_then(|v| Measurement::read(&v).map(|_| ()))
                    .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn only_a_parsed_document_can_supply_an_open_map_value() -> Result<()> {
        let input = br#"{"obj":{"key\"":[false,true,null,-123.456e-1,"\"}"]},"test":"ok"}"#;
        let value = decode(input, 512)?;
        let mut bytes = [0; 512];
        let n = encode_snapshot_bounded(&value, &mut bytes, 512, ContractError::Limit, encode)?;
        assert_eq!(bytes.get(..n), Some(input.as_slice()));
        assert!(
            encode_snapshot_bounded(&value, &mut bytes, 5, ContractError::Limit, encode).is_err()
        );
        assert!(decode(br#"{"key":1,"\u006bey":2}"#, 512).is_err());
        assert!(decode(br#"true, "extra":false"#, 512).is_err());
        Ok(())
    }
}
