use super::{CodecError, ErrorDocument, ErrorKind, json};

/// One validated, borrowed provider detail. Deliberately not printable.
#[non_exhaustive]
pub enum ErrorDetail<'a> {
    /// One standard invalid argument.
    Argument {
        /// Rejected argument name.
        name: &'a str,
        /// Machine-readable provider reason.
        reason: &'a str,
        /// Optional untrusted guidance.
        help: Option<&'a str>,
    },
    /// Reported resource usage and quota.
    Quota {
        /// Resource category.
        resource: &'a str,
        /// Provider limit.
        quota: u32,
        /// Current usage.
        current: u32,
    },
    /// One permission denied by the provider.
    Permission {
        /// Affected resource.
        resource: &'a str,
        /// Requested action.
        action: &'a str,
    },
    /// One message from an Instance field-to-messages map.
    Field {
        /// Affected field.
        name: &'a str,
        /// Untrusted diagnostic.
        message: &'a str,
    },
}

impl ErrorDocument {
    /// Visit typed detail entries in provider order, with no intermediate copies.
    /// Unknown error kinds are not reinterpreted as a known detail schema.
    pub fn visit_details(
        &self,
        mut inspect: impl FnMut(ErrorDetail<'_>),
    ) -> Result<(), CodecError> {
        if let Some(fields) = self.root.get("fields")? {
            fields.visit_fields(|name, messages| {
                for message in messages.array()? {
                    message.with_text(|message| inspect(ErrorDetail::Field { name, message }))?;
                }
                Ok(())
            })?;
        }
        if !matches!(
            self.kind,
            ErrorKind::InvalidArguments | ErrorKind::QuotasExceeded | ErrorKind::PermissionsDenied
        ) {
            return Ok(());
        }
        let Some(details) = self.root.get("details")? else {
            return Ok(());
        };
        for entry in details.array()? {
            match self.kind {
                ErrorKind::InvalidArguments => argument(entry, &mut inspect)?,
                ErrorKind::QuotasExceeded => {
                    let quota = number(entry, "quota")?;
                    let current = number(entry, "current")?;
                    entry.required("resource")?.with_text(|resource| {
                        inspect(ErrorDetail::Quota {
                            resource,
                            quota,
                            current,
                        });
                    })?;
                }
                ErrorKind::PermissionsDenied => {
                    let action = entry.required("action")?;
                    entry.required("resource")?.with_text(|resource| {
                        action.with_text(|action| {
                            inspect(ErrorDetail::Permission { resource, action })
                        })
                    })??;
                }
                _ => return Err(CodecError::InvalidVariant),
            }
        }
        Ok(())
    }
}

fn number(entry: &json::Value, field: &str) -> Result<u32, CodecError> {
    entry
        .required(field)?
        .unsigned()?
        .try_into()
        .map_err(|_| CodecError::InvalidInteger)
}

fn argument(
    entry: &json::Value,
    inspect: &mut impl FnMut(ErrorDetail<'_>),
) -> Result<(), CodecError> {
    let reason = entry.required("reason")?;
    let help = entry.get("help_message")?;
    entry.required("argument_name")?.with_text(|name| {
        reason.with_text(|reason| match help {
            Some(value) => value.with_text(|text| {
                inspect(ErrorDetail::Argument {
                    name,
                    reason,
                    help: Some(text),
                })
            }),
            None => {
                inspect(ErrorDetail::Argument {
                    name,
                    reason,
                    help: None,
                });
                Ok(())
            }
        })?
    })?
}
