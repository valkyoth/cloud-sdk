use super::*;
use crate::{generative::CreateBatch, identity::ResourceId};

/// The pinned schema describes text but declares an integer. Preserve the
/// two representations distinctly; neither is coerced to the other.
pub enum TranscriptText {
    /// UTF-8 transcript.
    Text(Text),
    /// Literal integer as declared in the OpenAPI schema.
    Integer(i64),
}

impl Parse for TranscriptText {
    fn parse(value: &Value) -> Result<Self, Error> {
        match value.kind() {
            Kind::Text => Text::parse(value).map(Self::Text),
            Kind::Number => Ok(Self::Integer(value.signed()?)),
            _ => Err(Error::Schema),
        }
    }
}

tag!(UsageKind,"Billing dimension.",Duration=>"duration",Tokens=>"tokens");
record!(AudioUsage,"Transcription accounting.",
    kind:UsageKind=>"type",seconds:Option<f64> =>"seconds");
impl AudioUsage {
    pub(in crate::generative) fn validate(&self) -> Result<(), Error> {
        if self.seconds.is_some_and(|s| s < 0.)
            || (self.kind == UsageKind::Duration && self.seconds.is_none())
        {
            return Err(Error::Schema);
        }
        Ok(())
    }
}
record!(Transcription,"One complete transcription.",
    text:TranscriptText=>"text",usage:Option<AudioUsage> =>"usage");

pub(super) fn audio(value: &Value) -> Result<Transcription, Error> {
    let result = Transcription::parse(value)?;
    if let Some(usage) = &result.usage {
        usage.validate()?;
    }
    Ok(result)
}

tag!(BatchKind,"Batch record discriminator.",Batch=>"batch");
record!(BatchErrors,"Errors encountered in validation or execution.",
    object:Text=>"object",data:Vec<BatchError> =>"data");
record!(BatchError,"An error does not imply that other records were not billed.",
    code:Text=>"code",line:Option<u64> =>"line",message:Text=>"message",param:Option<Text> =>"param");
record!(BatchCounts,"Completed and failed requests may coexist.",
    completed:u64=>"completed",failed:u64=>"failed",total:u64=>"total");
record!(BatchUsage,"Usage for submitted batch work, not an invoice.",
    kind:UsageKind=>"type",duration:Option<f64> =>"duration",
    input_tokens:Option<u64> =>"input_tokens",input_tokens_details:Option<InputTokens> =>"input_tokens_details",
    total_tokens:Option<u64> =>"total_tokens",output_tokens:Option<u64> =>"output_tokens",
    output_tokens_details:Option<ReasoningTokens> =>"output_tokens_details");

/// Last observed state. Unknown states never imply successful completion.
#[derive(Debug)]
#[non_exhaustive]
pub enum BatchStatus {
    /// Input validation.
    Validating,
    /// Execution in progress.
    InProgress,
    /// Results being finalized.
    Finalizing,
    /// Execution completed; some rows may have failed.
    Completed,
    /// Batch failed.
    Failed,
    /// Execution window expired.
    Expired,
    /// Cancellation in progress.
    Cancelling,
    /// Processing cancelled. Previously completed rows may be billable.
    Cancelled,
    /// An unrecognized provider state.
    Unknown(Text),
}
impl Parse for BatchStatus {
    fn parse(value: &Value) -> Result<Self, Error> {
        value.with_text(|s| {
            Ok(match s {
                "validating" => Self::Validating,
                "in_progress" => Self::InProgress,
                "finalizing" => Self::Finalizing,
                "completed" => Self::Completed,
                "failed" => Self::Failed,
                "expired" => Self::Expired,
                "cancelling" => Self::Cancelling,
                "cancelled" => Self::Cancelled,
                "" => return Err(Error::Schema),
                other => Self::Unknown(Text::copy_from(other)?),
            })
        })?
    }
}

record!(Batch,"One observed batch. File references are untrusted data, never dispatch targets.",
    id:Text=>"id",object:BatchKind=>"object",endpoint:Text=>"endpoint",model:Option<Text> =>"model",
    errors:Option<BatchErrors> =>"errors",input_file_id:Text=>"input_file_id",completion_window:Text=>"completion_window",
    status:BatchStatus=>"status",output_file_id:Option<Text> =>"output_file_id",error_file_id:Option<Text> =>"error_file_id",
    created_at:Option<u64> =>"created_at",in_progress_at:Option<u64> =>"in_progress_at",expires_at:Option<u64> =>"expires_at",
    finalizing_at:Option<u64> =>"finalizing_at",completed_at:Option<u64> =>"completed_at",failed_at:Option<u64> =>"failed_at",
    expired_at:Option<u64> =>"expired_at",cancelling_at:Option<u64> =>"cancelling_at",cancelled_at:Option<u64> =>"cancelled_at",
    request_counts:Option<BatchCounts> =>"request_counts",usage:Option<BatchUsage> =>"usage");

impl Batch {
    /// Positive completion evidence for all rows, not a guarantee of
    /// downstream output integrity or an instruction to fetch results.
    #[must_use]
    pub fn all_rows_completed(&self) -> bool {
        matches!(self.status, BatchStatus::Completed)
            && self
                .request_counts
                .as_ref()
                .is_some_and(|c| c.failed == 0 && c.total != 0 && c.completed == c.total)
            && self.errors.as_ref().is_none_or(|e| e.data.is_empty())
    }

    pub(super) fn validate(&self) -> Result<(), Error> {
        if !self.id.inspect(|id| ResourceId::new(id).is_ok())
            || self.endpoint.matches("")
            || self.input_file_id.matches("")
            || self.completion_window.matches("")
        {
            return Err(Error::Schema);
        }
        if let Some(c) = &self.request_counts
            && c.completed
                .checked_add(c.failed)
                .is_none_or(|n| n > c.total)
        {
            return Err(Error::Schema);
        }
        if let Some(usage) = &self.usage {
            if usage.duration.is_some_and(|d| d < 0.)
                || (usage.kind == UsageKind::Duration && usage.duration.is_none())
            {
                return Err(Error::Schema);
            }
            if let (Some(input), Some(output), Some(total)) =
                (usage.input_tokens, usage.output_tokens, usage.total_tokens)
                && input.checked_add(output) != Some(total)
            {
                return Err(Error::Schema);
            }
        }
        Ok(())
    }
}

pub(super) fn single(
    value: &Value,
    create: Option<&CreateBatch<'_>>,
    id: Option<ResourceId<'_>>,
) -> Result<Batch, Error> {
    let result = Batch::parse(value)?;
    result.validate()?;
    if let Some(request) = create {
        request.input_file_id.verify(&result.input_file_id)?;
        if !result.endpoint.matches(request.endpoint.wire())
            || !result
                .completion_window
                .matches(request.completion_window.wire())
        {
            return Err(Error::Binding);
        }
    }
    if id.is_some_and(|id| !result.id.matches(id.as_str())) {
        return Err(Error::Binding);
    }
    Ok(result)
}
