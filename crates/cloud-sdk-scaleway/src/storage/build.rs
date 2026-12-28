use cloud_sdk::transport::{
    HeaderName, MAX_REQUEST_TARGET_BYTES, RequestHeader, StatusCode, TransportResponse,
};
use core::fmt::Write;

use super::{
    Action, Error, Intent, ObjectKey, Request, Result, Storage, Text,
    digest::content_md5,
    execute::xml_media,
    request::{Data, Decoder, Rules},
    text::{Build, reserve},
};

pub(super) const OK: &[StatusCode] = &[StatusCode::OK];
pub(super) const DELETED: &[StatusCode] = &[StatusCode::NO_CONTENT];

impl<'a> Storage<'a> {
    pub(super) fn plan(
        self,
        action: Action,
        intent: Intent,
        key: Option<ObjectKey<'a>>,
        statuses: &'static [StatusCode],
        limit: usize,
    ) -> Result<Data<'a>> {
        let mut media = reserve(2)?;
        media.extend_from_slice(&xml_media()?);
        let mut data = Data {
            check: super::request::Check::None,
            client: self,
            action,
            intent,
            key,
            target: self.route(action, key)?,
            headers: reserve(4)?,
            payload: &[],
            document: None,
            binary: None,
            version: None,
            session: None,
            rules: Rules {
                statuses,
                media,
                headers: reserve(4)?,
                limit,
            },
        };
        data.retain(&["content-type", "x-amz-bucket-region"])?;
        if let Some(owner) = self.owner {
            match action {
                Action::CreateBucket | Action::OptionsObject | Action::PostObject => {
                    return Err(Error::Unsupported);
                }
                Action::ListBuckets => {}
                _ => data.header("x-amz-expected-bucket-owner", owner)?,
            }
        }
        Ok(data)
    }
}

impl<'a> Data<'a> {
    pub fn header(&mut self, name: &str, value: &str) -> Result<()> {
        RequestHeader::sensitive(name, value).map_err(|_| Error::Input)?;
        if self
            .headers
            .iter()
            .any(|(k, _)| k.as_str().eq_ignore_ascii_case(name))
        {
            return Err(Error::Input);
        }
        self.headers.try_reserve(1)?;
        self.headers.push((Text::copy(name)?, Text::copy(value)?));
        Ok(())
    }

    pub fn retain(&mut self, names: &[&'a str]) -> Result<()> {
        self.rules.headers.try_reserve(names.len())?;
        for name in names {
            self.rules
                .headers
                .push(HeaderName::new(name).map_err(|_| Error::Input)?);
        }
        Ok(())
    }

    pub fn query(&mut self, name: &'static str, value: &str) -> Result<()> {
        let mut target = Build::new(MAX_REQUEST_TARGET_BYTES);
        let current = self.target.as_str();
        let sep = if current.contains('?') { '&' } else { '?' };
        write!(target, "{current}{sep}{name}=")?;
        target.component(value, false)?;
        self.client.checked_target(&target.0)?;
        self.target = target.0;
        Ok(())
    }

    pub fn document(&mut self, content_type: &'static str, text: Text) -> Result<()> {
        self.header("content-type", content_type)?;
        self.header(
            "content-md5",
            content_md5(text.as_str().as_bytes())?.as_str(),
        )?;
        self.document = Some(text);
        Ok(())
    }

    pub fn finish<T>(self, decode: Decoder<T>) -> Result<Request<'a, T>> {
        // Enforce all aggregate limits while still in preparation.
        self.snapshot(&self.entries()?, &xml_media()?)?;
        Ok(Request { data: self, decode })
    }

    pub fn empty(self) -> Result<Request<'a, ()>> {
        self.finish(empty)
    }
}

fn empty(_: &Data<'_>, response: &TransportResponse<'_, '_>) -> Result<()> {
    crate::wire::empty_response(response.body()).map_err(Into::into)
}
