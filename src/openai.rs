use serde::{Deserialize, Serialize};

use crate::{
    chat::{ChatRequest, Message},
    failure::{Failure, FailureKind as F},
    provider::{Completion, FinishReason, Object, StreamEvent, Usage, UsageEvidence},
};

#[derive(Serialize)]
struct ChatPayload<'a> {
    model: &'a str,
    messages: &'a [Message],
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_completion_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stream_options: Option<StreamOptions>,
}

#[derive(Serialize)]
struct StreamOptions {
    include_usage: bool,
}

pub(crate) fn payload<'a>(
    request: &'a ChatRequest,
    model: &'a str,
    max_tokens: u32,
    public: bool,
) -> impl Serialize + 'a {
    ChatPayload {
        model,
        messages: &request.messages,
        stream: request.stream,
        max_tokens: (!public).then_some(max_tokens),
        max_completion_tokens: public.then_some(max_tokens),
        stream_options: request.stream.then_some(StreamOptions {
            include_usage: true,
        }),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum ResponseRole {
    Assistant,
}

#[derive(Deserialize)]
struct Reply {
    choices: Vec<Choice>,
    usage: Option<WireUsage>,
}

#[derive(Deserialize)]
struct Choice {
    index: u32,
    message: AssistantMessage,
    finish_reason: String,
}

#[derive(Deserialize)]
struct AssistantMessage {
    #[serde(rename = "role")]
    _role: ResponseRole,
    content: Option<String>,
    #[serde(flatten)]
    unsupported: UnsupportedOutput,
}

#[derive(Default, Deserialize)]
struct UnsupportedOutput {
    tool_calls: Option<serde::de::IgnoredAny>,
    function_call: Option<serde::de::IgnoredAny>,
    refusal: Option<serde::de::IgnoredAny>,
    audio: Option<serde::de::IgnoredAny>,
}

impl UnsupportedOutput {
    fn present(&self) -> bool {
        self.tool_calls.is_some()
            || self.function_call.is_some()
            || self.refusal.is_some()
            || self.audio.is_some()
    }
}

fn finish(value: &str) -> Result<FinishReason, Failure> {
    match value {
        "stop" => Ok(FinishReason::Stop),
        "length" => Ok(FinishReason::Length),
        "content_filter" => Ok(FinishReason::ContentFilter),
        _ => Err(F::Unsupported.into()),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct NativeUsage {
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    total_tokens: Option<u64>,
    prompt_tokens_details: Option<Object<PromptDetails>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
struct PromptDetails {
    cached_tokens: Option<u64>,
}

impl NativeUsage {
    pub(crate) fn downstream(self) -> Option<Usage> {
        let (prompt_tokens, completion_tokens, total_tokens) = (
            self.prompt_tokens?,
            self.completion_tokens?,
            self.total_tokens?,
        );
        if self
            .cached_tokens()
            .is_some_and(|cached| cached > prompt_tokens)
        {
            return None;
        }
        (prompt_tokens.checked_add(completion_tokens) == Some(total_tokens)).then_some(Usage {
            prompt_tokens,
            completion_tokens,
            total_tokens,
        })
    }

    pub(crate) fn cached_tokens(self) -> Option<u64> {
        self.prompt_tokens_details?.0.cached_tokens
    }
}

// A malformed usage object invalidates billing evidence without suppressing
// an otherwise valid text completion.
#[derive(Deserialize)]
#[serde(untagged)]
enum WireUsage {
    Counts(Object<NativeUsage>),
    Invalid(serde::de::IgnoredAny),
}

fn native_usage(value: Option<WireUsage>) -> Option<NativeUsage> {
    match value? {
        WireUsage::Counts(Object(counts)) if counts != NativeUsage::default() => Some(counts),
        _ => None,
    }
}

pub(crate) fn extract_usage(bytes: &[u8]) -> UsageEvidence {
    #[derive(Deserialize)]
    struct Envelope {
        usage: Option<WireUsage>,
    }
    serde_json::from_slice::<Object<Envelope>>(bytes)
        .ok()
        .and_then(|Object(envelope)| native_usage(envelope.usage))
        .map_or(UsageEvidence::Unknown, UsageEvidence::OpenAi)
}

pub(crate) fn complete(bytes: &[u8]) -> Result<Completion, Failure> {
    let Object(Reply { choices, usage }) =
        serde_json::from_slice(bytes).map_err(|_| F::Malformed)?;
    let [choice]: [Choice; 1] = choices.try_into().map_err(|_| F::Malformed)?;
    if choice.message.unsupported.present() {
        return Err(F::Unsupported.into());
    }
    if choice.index != 0 {
        return Err(F::Malformed.into());
    }
    Ok(Completion {
        text: choice.message.content.ok_or(F::Malformed)?,
        finish: finish(&choice.finish_reason)?,
        usage: native_usage(usage).map_or(UsageEvidence::Unknown, UsageEvidence::OpenAi),
    })
}

#[derive(Deserialize)]
struct Chunk {
    choices: Vec<DeltaChoice>,
    usage: Option<WireUsage>,
}

#[derive(Deserialize)]
struct DeltaChoice {
    index: u32,
    delta: Delta,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct Delta {
    #[serde(rename = "role")]
    _role: Option<ResponseRole>,
    content: Option<String>,
    #[serde(flatten)]
    unsupported: UnsupportedOutput,
}

#[derive(Default)]
pub(crate) struct Stream {
    finish: Option<FinishReason>,
    usage: Option<NativeUsage>,
    invalid_usage: bool,
}

impl Stream {
    pub(crate) fn evidence(&self) -> UsageEvidence {
        self.usage
            .map_or(UsageEvidence::Unknown, UsageEvidence::OpenAi)
    }
    pub(crate) fn event(&mut self, data: &[u8]) -> Result<Option<StreamEvent>, Failure> {
        if data == b"[DONE]" {
            let finish = self.finish.ok_or(F::Malformed)?;
            let usage = if self.invalid_usage {
                UsageEvidence::Unknown
            } else {
                self.evidence()
            };
            return Ok(Some(StreamEvent::Complete(finish, usage)));
        }
        let Object(Chunk { choices, usage }) =
            serde_json::from_slice(data).map_err(|_| F::Malformed)?;
        // Only a single final counter report can settle. Keep provisional
        // evidence for investigation even if later chunks invalidate it.
        if self.usage.is_some() {
            self.invalid_usage = true;
        } else if usage.is_some() {
            self.usage = native_usage(usage);
            self.invalid_usage |= self.usage.is_none();
        }
        if choices.is_empty() {
            return Ok(None);
        }
        let [choice]: [DeltaChoice; 1] = choices.try_into().map_err(|_| F::Malformed)?;
        if choice.delta.unsupported.present() {
            return Err(F::Unsupported.into());
        }
        if self.finish.is_some() || choice.index != 0 {
            return Err(F::Malformed.into());
        }
        self.finish = choice.finish_reason.as_deref().map(finish).transpose()?;
        Ok(choice
            .delta
            .content
            .filter(|text| !text.is_empty())
            .map(StreamEvent::Text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ambiguous_counters_never_settle_or_replace_valid_text() {
        for counters in [
            r#"{"prompt_tokens":90,"prompt_tokens":1,"completion_tokens":2,"total_tokens":3}"#,
            r#"{"prompt_tokens":1,"completion_tokens":2,"total_tokens":3,"prompt_tokens_details":{"cached_tokens":2}}"#,
            r#"{"prompt_tokens":1,"completion_tokens":2,"total_tokens":3,"prompt_tokens_details":{"cached_tokens":1,"cached_tokens":0}}"#,
            r#"{"prompt_tokens":1,"completion_tokens":2,"total_tokens":3,"prompt_tokens_details":[1]}"#,
            "[1,2,3,null]",
        ] {
            let reply = format!(
                r#"{{"choices":[{{"index":0,"message":{{"role":"assistant","content":"ok"}},"finish_reason":"stop"}}],"usage":{counters}}}"#
            );
            let completion = complete(reply.as_bytes()).unwrap();
            assert_eq!(completion.text, "ok");
            assert!(completion.usage.downstream().is_none());
            let evidence = extract_usage(reply.as_bytes());
            assert!(evidence.accounting(false, false).is_none());
            assert!(evidence.accounting(true, false).is_none());
        }
    }

    #[test]
    fn stream_counters_must_be_unique_and_final() {
        let stop = br#"{"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}"#.as_slice();
        let counts =
            br#"{"choices":[],"usage":{"prompt_tokens":2,"completion_tokens":1,"total_tokens":3}}"#
                .as_slice();
        let invalid = br#"{"choices":[],"usage":{"prompt_tokens":"bad"}}"#.as_slice();
        for frames in [
            vec![counts, stop],
            vec![stop, counts, counts],
            vec![stop, counts, invalid],
            vec![stop, invalid, counts],
        ] {
            let mut stream = Stream::default();
            for frame in frames {
                stream.event(frame).unwrap();
            }
            assert!(stream.evidence().downstream().is_some());
            let Some(StreamEvent::Complete(_, terminal)) = stream.event(b"[DONE]").unwrap() else {
                panic!("expected terminal");
            };
            assert!(terminal.accounting(false, false).is_none());
            assert!(terminal.downstream().is_none());
        }
    }

    #[test]
    fn usage_requires_checked_consistent_counters() {
        for value in [
            json!({"prompt_tokens": 1, "completion_tokens": 2}),
            json!({"prompt_tokens": 1, "completion_tokens": 2, "total_tokens": 4}),
            json!({"prompt_tokens": u64::MAX, "completion_tokens": 1, "total_tokens": 0}),
        ] {
            assert!(
                extract_usage(&serde_json::to_vec(&json!({"usage":value})).unwrap())
                    .downstream()
                    .is_none()
            );
        }
        assert!(
            extract_usage(
                br#"{"usage":{"prompt_tokens":1,"completion_tokens":2,"total_tokens":3}}"#
            )
            .downstream()
            .is_some()
        );
    }
}

#[cfg(test)]
mod release_tests {
    use super::*;

    #[test]
    fn public_chat_payload_uses_the_documented_completion_budget() {
        let request: ChatRequest = serde_json::from_value(serde_json::json!({
            "model":"chat","stream":true,"messages":[{"role":"user","content":"fixture"}]
        }))
        .unwrap();
        let body = serde_json::to_value(payload(&request, "upstream-model", 25, true)).unwrap();
        assert_eq!(body["model"], "upstream-model");
        assert_eq!(body["max_completion_tokens"], 25);
        assert_eq!(body["stream_options"]["include_usage"], true);
        assert!(body.get("max_tokens").is_none());
        let mock = serde_json::to_value(payload(&request, "mock", 25, false)).unwrap();
        assert_eq!(mock["max_tokens"], 25);
        assert!(mock.get("max_completion_tokens").is_none());
    }
}
