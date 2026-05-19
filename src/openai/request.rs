//! OpenAI `/v1/chat/completions` request types (the subset we honor).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
pub struct ChatCompletionRequest {
    pub model: String,
    pub messages: Vec<Message>,

    #[serde(default)]
    pub stream: bool,

    /// Accepted but ignored — the Copilot SDK does not expose temperature.
    #[serde(default)]
    pub temperature: Option<f32>,

    /// Accepted but currently rendered into the prompt as text via PromptGuided.
    /// openhuman-core's `OpenAiCompatibleProvider` only sets this when a
    /// provider declares `native_tool_calling = true`, so we don't expect to
    /// receive it. If we do, we log a warning.
    #[serde(default)]
    pub tools: Option<serde_json::Value>,

    /// Catch-all so unknown fields don't break deserialization.
    #[serde(flatten)]
    pub _extra: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Message {
    pub role: Role,
    #[serde(default)]
    pub content: Option<MessageContent>,
    #[serde(default)]
    pub name: Option<String>,
    /// For role=tool messages, openhuman-core's PromptGuided path doesn't
    /// usually emit tool_call_id, but we accept it defensively.
    #[serde(default)]
    pub tool_call_id: Option<String>,
}

/// `content` can be a string or (in modern OpenAI) an array of parts. We
/// flatten to text. Image/audio parts are dropped with a warning.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum MessageContent {
    Text(String),
    Parts(Vec<ContentPart>),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentPart {
    Text { text: String },
    /// Anything else — image_url, input_audio, etc. — captured but ignored.
    #[serde(other)]
    Other,
}

impl MessageContent {
    pub fn as_text(&self) -> String {
        match self {
            MessageContent::Text(t) => t.clone(),
            MessageContent::Parts(parts) => parts
                .iter()
                .filter_map(|p| match p {
                    ContentPart::Text { text } => Some(text.as_str()),
                    ContentPart::Other => None,
                })
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }
}
