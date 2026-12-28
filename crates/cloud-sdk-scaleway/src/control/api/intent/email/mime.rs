use super::*;

// Technical limitations in transactional-email/v1alpha1/schema.yml, SHA-256
// a0dfd560cc13e8d9ec620ffd1311cbb99e1faa7b6953930b0aa1c950bedd4297.
// The three vendor wildcards require a dot followed by a concrete suffix.
const ALLOWED: &[&str] = &[
    "application/acad-template",
    "application/acad",
    "application/autocad_dwg",
    "application/autocad_dxf",
    "application/dwf",
    "application/dxf",
    "application/ics",
    "application/msexcel",
    "application/msword",
    "application/octet-stream",
    "application/pdf",
    "application/pkcs10",
    "application/pkcs7-mime",
    "application/pkcs7-signature",
    "application/rtf",
    "application/vnd.apple.pkpass",
    "application/vnd.dwt",
    "application/vnd.groove-vcard",
    "application/vnd.ms-excel",
    "application/vnd.ms-excel.*",
    "application/vnd.ms-powerpoint",
    "application/vnd.ms-powerpoint.*",
    "application/vnd.ms-word",
    "application/vnd.ms-word.*",
    "application/vnd.oasis.opendocument.chart",
    "application/vnd.oasis.opendocument.database",
    "application/vnd.oasis.opendocument.formula",
    "application/vnd.oasis.opendocument.graphics-template",
    "application/vnd.oasis.opendocument.graphics",
    "application/vnd.oasis.opendocument.image",
    "application/vnd.oasis.opendocument.presentation-template",
    "application/vnd.oasis.opendocument.presentation",
    "application/vnd.oasis.opendocument.spreadsheet-template",
    "application/vnd.oasis.opendocument.spreadsheet",
    "application/vnd.oasis.opendocument.text-master",
    "application/vnd.oasis.opendocument.text-template",
    "application/vnd.oasis.opendocument.text-web",
    "application/vnd.oasis.opendocument.text",
    "application/vnd.openofficeorg.extension",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    "application/vnd.openxmlformats-officedocument.presentationml.slideshow",
    "application/vnd.openxmlformats-officedocument.presentationml.template",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.template",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.template",
    "application/x-dwf",
    "application/x-dwg",
    "application/x-dwt",
    "application/x-dxf",
    "application/x-ole-storage",
    "application/x-pdf",
    "application/x-pkcs12",
    "application/x-pkcs7-certificates",
    "application/x-pkcs7-certreqresp",
    "application/x-pkcs7-crl",
    "application/x-pkcs7-mime",
    "application/x-pkcs7-signature",
    "application/x-zip-compressed",
    "application/xml",
    "application/zip",
    "audio/mpeg",
    "audio/ogg",
    "audio/wav",
    "audio/x-wav",
    "image/bmp",
    "image/gif",
    "image/heic",
    "image/heif",
    "image/jpeg",
    "image/jpg",
    "image/png",
    "image/svg+xml",
    "image/tiff",
    "image/vnd.dwg",
    "image/vnd.dxf",
    "image/webp",
    "image/x-bmp",
    "image/x-ms-bmp",
    "message/rfc822",
    "model/gltf+json",
    "model/iges",
    "model/step",
    "model/stl",
    "model/vnd.dwf",
    "model/vnd.parasolid.transmit.text",
    "multipart/x-zip",
    "text/calendar",
    "text/csv",
    "text/html",
    "text/plain",
    "text/vcard",
    "text/x-vcard",
    "text/xml",
];

fn token(v: &str) -> bool {
    !v.is_empty()
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'_' | b'-'))
}

fn matches(pattern: &str, media: &str) -> bool {
    if let Some(prefix) = pattern.strip_suffix('*') {
        return media
            .split_at_checked(prefix.len())
            .is_some_and(|(stem, suffix)| {
                stem.eq_ignore_ascii_case(prefix) && suffix.split('.').all(token)
            });
    }
    media.eq_ignore_ascii_case(pattern)
}

fn media_type(raw: &str) -> Result<()> {
    line(raw, 255)?;
    let mut parts = raw.split(';');
    let base = parts.next().ok_or(ContractError::Missing)?;
    if !ALLOWED.iter().any(|allowed| matches(allowed, base)) {
        return Err(ContractError::Value);
    }
    // Permit simple attributes, including the documented text/html;
    // charset="utf8". A filename, boundary or transfer encoding cannot be
    // introduced via a parameter instead of the typed attachment fields.
    let mut seen = [false; 3];
    for param in parts {
        let (key, value) = param
            .trim_start_matches(' ')
            .split_once('=')
            .ok_or(ContractError::Value)?;
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(value);
        if !token(value) {
            return Err(ContractError::Value);
        }
        let Some(index) = ["charset", "method", "component"]
            .iter()
            .position(|k| key.eq_ignore_ascii_case(k))
        else {
            return Err(ContractError::Value);
        };
        if index != 0 && !base.eq_ignore_ascii_case("text/calendar") {
            return Err(ContractError::Value);
        }
        let slot = seen.get_mut(index).ok_or(ContractError::Value)?;
        if *slot {
            return Err(ContractError::Duplicate);
        }
        *slot = true;
    }
    Ok(())
}

pub(super) fn attachments(s: Subject<'_>) -> Result<()> {
    let files = parts(s, "attachments")?;
    if files.len() > 32 {
        return Err(ContractError::Limit);
    }
    let mut remaining = 2_000_000usize;
    for file in files {
        let fields = object(file)?;
        let name = required(fields, "name")?;
        line(name, 255)?;
        if name.trim() != name
            || name.contains(['/', '\\', '"', ';', ':'])
            || matches!(name, "." | "..")
        {
            return Err(ContractError::Value);
        }
        media_type(required(fields, "type")?)?;
        let Some(Part::Bytes(bytes)) = member(fields, "content") else {
            return Err(ContractError::Missing);
        };
        if bytes.is_empty() {
            return Err(ContractError::Value);
        }
        remaining = remaining
            .checked_sub(bytes.len())
            .ok_or(ContractError::Limit)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_types_and_concrete_vendor_subtypes_only() {
        assert_eq!(ALLOWED.len(), 94);
        for &allowed in ALLOWED {
            if allowed.ends_with('*') {
                assert!(media_type(allowed).is_err());
                assert!(media_type(&allowed.replace('*', "sheet.macroEnabled.12")).is_ok());
            } else {
                assert!(media_type(allowed).is_ok());
            }
        }
        for v in [
            r#"text/html; charset="utf8""#,
            "TEXT/PLAIN;charset=utf-8",
            "text/calendar; method=REQUEST",
        ] {
            assert_eq!(media_type(v), Ok(()));
        }
        for v in [
            "application/vnd.ms-word.",
            "application/vnd.ms-word..bad",
            "application/vnd.ms-excelBAD",
            "image/svg",
            "text/plain\n",
            "text/html; charset=\"utf8",
            "text/csv;charset=a;Charset=b",
            "message/rfc822;boundary=foo",
            "application/pdf;name=shadow",
            "image/*",
            "text/plain;",
        ] {
            assert!(media_type(v).is_err());
        }
    }
}
