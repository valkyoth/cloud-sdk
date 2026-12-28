use super::*;
use crate::wire::Encoded;

pub(super) enum Payload<'a> {
    Json(SecretBuffer<'a>, usize),
    Multipart(Encoded<'a>),
}
impl Payload<'_> {
    pub(super) fn bytes(&self) -> &[u8] {
        match self {
            Self::Json(bytes, n) => bytes
                .as_slice()
                .get(..*n)
                .unwrap_or_else(|| unreachable!("measured encoding")),
            Self::Multipart(body) => body.as_bytes(),
        }
    }
}

impl<'a> Request<'a> {
    pub(super) fn payload(
        self,
        project: ProjectId<'a>,
        body: &'a mut [u8],
        header: &'a mut [u8],
        limits: Limits,
    ) -> Result<(Payload<'a>, &'a str), Error> {
        let max = limits.request.min(cloud_sdk::operation::LARGE_BODY_BYTES);
        if let Self::Audio(audio) | Self::AudioStream(audio) = self {
            let (body, media) = audio.encode(body, header, max, self.operation().streaming())?;
            return Ok((Payload::Multipart(body), media));
        }
        let mut body = SecretBuffer::new(body);
        let size = encode_snapshot_bounded(
            (self, limits, project),
            body.as_mut_slice(),
            max,
            Error::Limit,
            |(req, budget, project), out| match req {
                Self::ListModels
                | Self::ListBatch(_)
                | Self::GetBatch(_)
                | Self::CancelBatch(_)
                | Self::DeleteBatch(_) => Ok(()),
                Self::Chat(req) => req.encode(out, budget, false),
                Self::Response(req) => req.encode(out, budget, false),
                Self::ChatStream(req) => req.encode(out, budget, true),
                Self::ResponseStream(req) => req.encode(out, budget, true),
                Self::Embedding(req) => req.encode(out),
                Self::Rerank(req) => req.encode(out),
                Self::CreateBatch(req) => req.encode(out, project),
                Self::Audio(_) | Self::AudioStream(_) => Err(Error::Binding),
            },
        )?;
        Ok((Payload::Json(body, size), "application/json"))
    }
}
