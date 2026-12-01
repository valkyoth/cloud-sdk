use crate::cloud::shared::{CloudLabels, CloudRequestError, CloudText};
use crate::prepared::{HetznerPreparationError, JsonWriter, encode_object};

/// Provider-valid project-local token name.
#[derive(Clone, Copy)]
pub struct TokenName<'a>(&'a str);

impl<'a> TokenName<'a> {
    /// Validate the alphabet, reserved prefixes, numeric-only exclusion and length.
    pub fn new(value: &'a str) -> Result<Self, CloudRequestError> {
        if value.is_empty()
            || value.len() > 192
            || value.bytes().all(|b| b.is_ascii_digit())
            || !value
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
            || ["hetzner.cloud", "hetzner.de", "hetzner.com"]
                .iter()
                .any(|prefix| value.starts_with(prefix))
        {
            return Err(CloudRequestError::InvalidName);
        }
        Ok(Self(value))
    }
}

/// Monthly net cost cap in the account currency, represented without floating point.
#[derive(Clone, Copy)]
pub struct CostCap<'a>(&'a str);

impl<'a> CostCap<'a> {
    /// Accept exactly 1.00 through 20000.00 in canonical decimal notation.
    pub fn new(value: &'a str) -> Result<Self, CloudRequestError> {
        let (whole, fraction) = value
            .split_once('.')
            .ok_or(CloudRequestError::InvalidText)?;
        if whole.is_empty()
            || whole.len() > 5
            || whole.starts_with('0')
            || !whole.bytes().all(|b| b.is_ascii_digit())
            || fraction.len() != 2
            || !fraction.bytes().all(|b| b.is_ascii_digit())
            || (whole.len() == 5 && (whole > "20000" || (whole == "20000" && fraction != "00")))
        {
            return Err(CloudRequestError::InvalidText);
        }
        Ok(Self(value))
    }
}

/// Token creation; omitting a cost cap delegates to the provider billing default.
#[derive(Clone, Copy)]
pub struct CreateToken<'a> {
    /// Project-unique name.
    pub name: TokenName<'a>,
    /// Immutable type ID or name.
    pub token_type: CloudText<'a>,
    /// Optional initial labels.
    pub labels: Option<CloudLabels<'a>>,
    /// Applies to usage-based tokens only.
    pub cost_cap: Option<CostCap<'a>>,
}

/// Changes to an existing token. Supplied labels replace the complete label set.
#[derive(Clone, Copy, Default)]
pub struct UpdateToken<'a> {
    /// New name; omission preserves the existing name.
    pub name: Option<TokenName<'a>>,
    /// Replacement labels; an explicit empty map clears them.
    pub labels: Option<CloudLabels<'a>>,
    /// New monthly cap. The service enforces current usage and token type.
    pub cost_cap: Option<CostCap<'a>>,
}

impl CreateToken<'_> {
    /// Serialize the request to caller storage without allocating.
    pub fn write_json(self, out: &mut [u8]) -> Result<usize, HetznerPreparationError> {
        encode_object(out, |writer, first| {
            writer.field_string(first, "inference_token_type", self.token_type.as_str())?;
            UpdateToken {
                name: Some(self.name),
                labels: self.labels,
                cost_cap: self.cost_cap,
            }
            .fields(writer, first)
        })
    }
}

impl UpdateToken<'_> {
    /// Serialize only fields the caller requested.
    pub fn write_json(self, out: &mut [u8]) -> Result<usize, HetznerPreparationError> {
        encode_object(out, |writer, first| self.fields(writer, first))
    }

    fn fields(
        self,
        writer: &mut JsonWriter<'_, '_>,
        first: &mut bool,
    ) -> Result<(), HetznerPreparationError> {
        if let Some(name) = self.name {
            writer.field_string(first, "name", name.0)?;
        }
        if let Some(labels) = self.labels {
            writer.field_labels(first, "labels", labels)?;
        }
        if let Some(cap) = self.cost_cap {
            writer.field(first, "cost_cap")?;
            writer.begin_object()?;
            writer.field_string(&mut true, "net", cap.0)?;
            writer.end_object()?;
        }
        Ok(())
    }
}
