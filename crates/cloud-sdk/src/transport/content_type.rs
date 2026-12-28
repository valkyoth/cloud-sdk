//! Bounded HTTP media-type validation for requests and responses.

use core::fmt;

/// Maximum content-type header value length admitted by the core contract.
pub const MAX_CONTENT_TYPE_BYTES: usize = 128;

/// Content-type validation error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ContentTypeError {
    /// Content types must not be empty.
    Empty,
    /// Content types exceed [`MAX_CONTENT_TYPE_BYTES`].
    TooLong,
    /// Content types must contain a valid ASCII media type and parameters.
    Invalid,
}

impl_static_error!(ContentTypeError,
    Self::Empty => "content type is empty",
    Self::TooLong => "content type exceeds the length limit",
    Self::Invalid => "content type is invalid",
);

/// Borrowed, validated HTTP content type.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct ContentType<'a> {
    value: &'a str,
    essence_len: usize,
}

impl<'a> ContentType<'a> {
    /// `application/json`.
    pub const JSON: Self = Self {
        value: "application/json",
        essence_len: 16,
    };

    /// `application/x-www-form-urlencoded`.
    pub const FORM_URLENCODED: Self = Self {
        value: "application/x-www-form-urlencoded",
        essence_len: 33,
    };

    /// Validates a content-type header value conservatively.
    pub fn new(value: &'a str) -> Result<Self, ContentTypeError> {
        if value.is_empty() {
            return Err(ContentTypeError::Empty);
        }
        if value.len() > MAX_CONTENT_TYPE_BYTES {
            return Err(ContentTypeError::TooLong);
        }
        if value.ends_with(' ') || !value.bytes().all(|byte| (b' '..=b'~').contains(&byte)) {
            return Err(ContentTypeError::Invalid);
        }

        let essence_len = value.find(';').unwrap_or(value.len());
        let essence = value.get(..essence_len).ok_or(ContentTypeError::Invalid)?;
        validate_essence(essence)?;
        validate_parameters(value.get(essence_len..).ok_or(ContentTypeError::Invalid)?)?;
        Ok(Self { value, essence_len })
    }

    /// Returns the complete validated header value.
    #[must_use]
    pub const fn as_str(self) -> &'a str {
        self.value
    }

    /// Returns the media-type essence without parameters.
    #[must_use]
    pub fn essence(self) -> &'a str {
        self.value.get(..self.essence_len).unwrap_or_default()
    }

    /// Reports whether this content type has the supplied media-type essence.
    #[must_use]
    pub fn matches(self, media_type: MediaType<'_>) -> bool {
        self.essence().eq_ignore_ascii_case(media_type.as_str())
    }
}

impl fmt::Debug for ContentType<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ContentType([redacted])")
    }
}

/// Borrowed media-type essence used by response policies.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MediaType<'a> {
    value: &'a str,
}

impl<'a> MediaType<'a> {
    /// `application/json`.
    pub const JSON: Self = Self {
        value: "application/json",
    };

    /// `application/octet-stream`.
    pub const OCTET_STREAM: Self = Self {
        value: "application/octet-stream",
    };

    /// `application/xml`.
    pub const APPLICATION_XML: Self = Self {
        value: "application/xml",
    };

    /// `text/xml`.
    pub const TEXT_XML: Self = Self { value: "text/xml" };

    /// `application/x-www-form-urlencoded`.
    pub const FORM_URLENCODED: Self = Self {
        value: "application/x-www-form-urlencoded",
    };

    /// `text/plain`.
    pub const TEXT_PLAIN: Self = Self {
        value: "text/plain",
    };

    /// `text/event-stream`, the Server-Sent Events media type.
    pub const EVENT_STREAM: Self = Self {
        value: "text/event-stream",
    };

    /// `application/yaml`.
    pub const APPLICATION_YAML: Self = Self {
        value: "application/yaml",
    };

    /// `text/yaml`.
    pub const TEXT_YAML: Self = Self { value: "text/yaml" };

    /// Validates a media-type essence without parameters.
    pub const fn new(value: &'a str) -> Result<Self, ContentTypeError> {
        if value.is_empty() {
            return Err(ContentTypeError::Empty);
        }
        if value.len() > MAX_CONTENT_TYPE_BYTES {
            return Err(ContentTypeError::TooLong);
        }
        match validate_essence(value) {
            Ok(()) => Ok(Self { value }),
            Err(error) => Err(error),
        }
    }

    /// Returns the validated media-type essence.
    #[must_use]
    pub const fn as_str(self) -> &'a str {
        self.value
    }
}

/// Borrowed, validated content type captured in stable response-header storage.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct ResponseContentType<'a> {
    value: ContentType<'a>,
}

impl<'a> ResponseContentType<'a> {
    /// Validates one response header value without copying it.
    pub fn new(value: &'a str) -> Result<Self, ContentTypeError> {
        ContentType::new(value).map(|value| Self { value })
    }

    /// Returns the complete validated header value.
    #[must_use]
    pub const fn as_str(self) -> &'a str {
        self.value.as_str()
    }

    /// Returns the validated borrowed view.
    #[must_use]
    pub const fn as_content_type(self) -> ContentType<'a> {
        self.value
    }

    /// Reports whether this response has the supplied media-type essence.
    #[must_use]
    pub fn matches(self, media_type: MediaType<'_>) -> bool {
        self.as_content_type().matches(media_type)
    }
}

impl fmt::Debug for ResponseContentType<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ResponseContentType([redacted])")
    }
}

const fn validate_essence(value: &str) -> Result<(), ContentTypeError> {
    let mut remaining = value.as_bytes();
    let mut separator = false;
    while let Some((&byte, rest)) = remaining.split_first() {
        if byte == b'/' {
            if separator || remaining.len() == value.len() || rest.is_empty() {
                return Err(ContentTypeError::Invalid);
            }
            separator = true;
        } else if !is_http_token_byte(byte) {
            return Err(ContentTypeError::Invalid);
        }
        remaining = rest;
    }
    if !separator {
        return Err(ContentTypeError::Invalid);
    }
    Ok(())
}

fn validate_parameters(mut value: &str) -> Result<(), ContentTypeError> {
    while !value.is_empty() {
        let Some(rest) = value.strip_prefix(';') else {
            return Err(ContentTypeError::Invalid);
        };
        value = trim_ows_start(rest);
        let name_len = value
            .bytes()
            .take_while(|byte| is_http_token_byte(*byte))
            .count();
        if name_len == 0 {
            return Err(ContentTypeError::Invalid);
        }
        value = value.get(name_len..).ok_or(ContentTypeError::Invalid)?;
        let Some(rest) = value.strip_prefix('=') else {
            return Err(ContentTypeError::Invalid);
        };
        value = parse_parameter_value(rest)?;
        value = trim_ows_start(value);
        if !value.is_empty() && !value.starts_with(';') {
            return Err(ContentTypeError::Invalid);
        }
    }
    Ok(())
}

fn parse_parameter_value(value: &str) -> Result<&str, ContentTypeError> {
    if let Some(mut quoted) = value.strip_prefix('"') {
        loop {
            let Some(byte) = quoted.bytes().next() else {
                return Err(ContentTypeError::Invalid);
            };
            quoted = quoted.get(1..).ok_or(ContentTypeError::Invalid)?;
            match byte {
                b'"' => return Ok(quoted),
                b'\\' => {
                    let escaped = quoted.bytes().next().ok_or(ContentTypeError::Invalid)?;
                    if !(b' '..=b'~').contains(&escaped) {
                        return Err(ContentTypeError::Invalid);
                    }
                    quoted = quoted.get(1..).ok_or(ContentTypeError::Invalid)?;
                }
                b' '..=b'~' => {}
                _ => return Err(ContentTypeError::Invalid),
            }
        }
    }

    let token_len = value
        .bytes()
        .take_while(|byte| is_http_token_byte(*byte))
        .count();
    if token_len == 0 {
        return Err(ContentTypeError::Invalid);
    }
    value.get(token_len..).ok_or(ContentTypeError::Invalid)
}

fn trim_ows_start(value: &str) -> &str {
    value.trim_start_matches([' ', '\t'])
}

const fn is_http_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

#[cfg(test)]
mod tests {
    use super::{ContentType, ContentTypeError, MediaType, ResponseContentType};

    #[test]
    fn validates_media_types_and_parameters_conservatively() {
        assert_eq!(
            ContentType::FORM_URLENCODED.essence(),
            MediaType::FORM_URLENCODED.as_str()
        );
        for value in [
            "application/json",
            "Application/JSON",
            "application/json;charset=utf-8",
            "application/json; charset=\"utf-8\"",
            "application/problem+json; note=\"escaped\\\"quote\"",
        ] {
            assert!(ContentType::new(value).is_ok(), "{value}");
        }
        for value in [
            "application",
            "application/",
            "/json",
            "application/json/extra",
            "application/json;",
            "application/json; charset",
            "application/json; =utf-8",
            "application/json; charset=",
            "application/json; charset=\"unterminated",
            "application/json ; charset=utf-8",
            "application/json; charset=utf-8 ",
            "application/json; charset=\"utf-8\" ",
        ] {
            assert_eq!(ContentType::new(value), Err(ContentTypeError::Invalid));
        }

        assert_eq!(
            ResponseContentType::new("application/json; charset=utf-8 "),
            Err(ContentTypeError::Invalid)
        );
    }

    #[test]
    fn response_content_types_are_borrowed_bounded_and_match_by_essence() {
        let response = ResponseContentType::new("Application/JSON; charset=utf-8");
        assert!(response.is_ok());
        if let Ok(response) = response {
            assert_eq!(response.as_str(), "Application/JSON; charset=utf-8");
            assert!(response.matches(MediaType::JSON));
            assert!(!response.matches(MediaType::new("text/plain").unwrap_or(MediaType::JSON)));
        } else {
            unreachable!("response content-type fixture construction failed");
        }
    }

    #[test]
    fn xml_policies_distinguish_exact_essences_from_suffixes() {
        for (essence, expected) in [
            ("application/xml", MediaType::APPLICATION_XML),
            ("text/xml", MediaType::TEXT_XML),
        ] {
            assert_eq!(MediaType::new(essence), Ok(expected));
            for (wire, accepted) in [
                (
                    "Application/XML; charset=utf-8",
                    expected == MediaType::APPLICATION_XML,
                ),
                ("TEXT/xml", expected == MediaType::TEXT_XML),
                ("application/example+xml", false),
                ("text/xml-extra", false),
                ("application/json", false),
            ] {
                assert_eq!(
                    ResponseContentType::new(wire).map(|media| media.matches(expected)),
                    Ok(accepted)
                );
            }
        }
    }

    #[test]
    fn static_octet_stream_policy_matches_only_binary_essence() {
        const BINARY: &[MediaType<'static>] = &[MediaType::OCTET_STREAM];
        assert_eq!(
            MediaType::new("application/octet-stream"),
            Ok(MediaType::OCTET_STREAM)
        );
        for (value, admitted) in [
            ("application/octet-stream", true),
            ("Application/Octet-Stream; version=1", true),
            ("application/octet-stream+json", false),
            ("application/json", false),
            ("text/plain", false),
        ] {
            assert_eq!(
                ResponseContentType::new(value)
                    .map(|media| { BINARY.iter().any(|expected| media.matches(*expected)) }),
                Ok(admitted)
            );
        }
    }

    #[test]
    fn static_media_types_use_the_same_token_grammar() {
        const MEDIA: Result<MediaType<'static>, ContentTypeError> =
            MediaType::new("application/octet-stream");
        assert_eq!(MEDIA.map(MediaType::as_str), Ok("application/octet-stream"));
        for invalid in [
            "/", "a", "/subtype", "type/", "a//b", "a/b/c", "a b/c", "a/b c", "a/b\r",
        ] {
            assert_eq!(MediaType::new(invalid), Err(ContentTypeError::Invalid));
        }
    }

    #[test]
    fn media_type_rejects_parameters() {
        assert!(MediaType::new("application/problem+json").is_ok());
        assert_eq!(
            MediaType::new("application/json; charset=utf-8"),
            Err(ContentTypeError::Invalid)
        );
    }
}
