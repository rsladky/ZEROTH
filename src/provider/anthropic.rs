use anyhow::{bail, Result};
use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;

use crate::message::{Message, Role, ToolCall};
use crate::tools::{AgentResponse, ToolDef};
use super::{Provider, ProviderResponse};

const API_URL: &str = "https://api.anthropic.com/v1/messages";
const ANTHROPIC_VERSION: &str = "2023-06-01";

pub struct AnthropicProvider {
    api_key: String,
    model: String,
    client: reqwest::Client,
}

impl AnthropicProvider {
    pub fn new(api_key: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            model: model.into(),
            client: reqwest::Client::new(),
        }
    }

    fn build_request(
        &self,
        messages: &[Message],
        tools: &[ToolDef],
        stream: bool,
    ) -> ApiRequest {
        let system = messages
            .iter()
            .find(|m| m.role == Role::System)
            .map(|m| m.content.clone());

        let api_messages: Vec<ApiMessage> = messages
            .iter()
            .filter(|m| m.role != Role::System)
            .map(to_api_message)
            .collect();

        let api_tools = tools
            .iter()
            .map(|t| ApiTool {
                name: t.name.clone(),
                description: t.description.clone(),
                input_schema: t.input_schema.clone(),
            })
            .collect();

        ApiRequest {
            model: self.model.clone(),
            max_tokens: 4096,
            system,
            messages: api_messages,
            tools: api_tools,
            stream,
        }
    }
}

fn to_api_message(m: &Message) -> ApiMessage {
    match m.role {
        Role::User => ApiMessage {
            role: "user",
            content: ApiContent::Text(m.content.clone()),
        },
        Role::Assistant => {
            if m.tool_calls.is_empty() {
                ApiMessage {
                    role: "assistant",
                    content: ApiContent::Text(m.content.clone()),
                }
            } else {
                let mut blocks = Vec::new();
                if !m.content.is_empty() {
                    blocks.push(ContentBlockOut::Text { text: m.content.clone() });
                }
                for call in &m.tool_calls {
                    blocks.push(ContentBlockOut::ToolUse {
                        id: call.id.clone(),
                        name: call.name.clone(),
                        input: call.arguments.clone(),
                    });
                }
                ApiMessage {
                    role: "assistant",
                    content: ApiContent::Blocks(blocks),
                }
            }
        }
        Role::Tool => ApiMessage {
            role: "user",
            content: ApiContent::Blocks(vec![ContentBlockOut::ToolResult {
                tool_use_id: m.tool_call_id.clone().unwrap_or_default(),
                content: m.content.clone(),
            }]),
        },
        Role::System => unreachable!("system handled separately"),
    }
}

#[derive(Serialize)]
struct ApiMessage {
    role: &'static str,
    content: ApiContent,
}

#[derive(Serialize)]
#[serde(untagged)]
enum ApiContent {
    Text(String),
    Blocks(Vec<ContentBlockOut>),
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ContentBlockOut {
    Text { text: String },
    ToolUse { id: String, name: String, input: Value },
    ToolResult { tool_use_id: String, content: String },
}

#[derive(Serialize)]
struct ApiTool {
    name: String,
    description: String,
    input_schema: Value,
}

#[derive(Serialize)]
struct ApiRequest {
    model: String,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
    messages: Vec<ApiMessage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<ApiTool>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    stream: bool,
}

#[derive(Deserialize)]
struct ApiResponse {
    #[serde(default)]
    content: Vec<ContentBlockIn>,
    #[serde(default)]
    error: Option<ApiError>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ContentBlockIn {
    Text { text: String },
    ToolUse { id: String, name: String, input: Value },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct ApiError {
    message: String,
}

#[derive(Deserialize)]
struct StreamEvent {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    delta: Option<StreamDelta>,
}

#[derive(Deserialize)]
struct StreamDelta {
    #[serde(default)]
    text: Option<String>,
}

async fn extract_error_message(response: reqwest::Response) -> String {
    let status = response.status();
    let bytes = response.bytes().await.unwrap_or_default();
    serde_json::from_slice::<ApiResponse>(&bytes)
        .ok()
        .and_then(|b| b.error)
        .map(|e| e.message)
        .unwrap_or_else(|| format!("HTTP {status}: {}", String::from_utf8_lossy(&bytes)))
}

#[async_trait]
impl Provider for AnthropicProvider {
    async fn send_message(&self, messages: &[Message]) -> Result<ProviderResponse> {
        let request = self.build_request(messages, &[], false);
        let response = self
            .client
            .post(API_URL)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("content-type", "application/json")
            .json(&request)
            .send()
            .await?;

        if !response.status().is_success() {
            bail!("Anthropic API error: {}", extract_error_message(response).await);
        }

        let body: ApiResponse = response.json().await?;
        let text = body
            .content
            .into_iter()
            .filter_map(|b| match b {
                ContentBlockIn::Text { text } => Some(text),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("");

        Ok(ProviderResponse { content: text })
    }

    async fn stream_message(
        &self,
        messages: &[Message],
        tx: UnboundedSender<String>,
    ) -> Result<ProviderResponse> {
        let request = self.build_request(messages, &[], true);

        let response = self
            .client
            .post(API_URL)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("content-type", "application/json")
            .json(&request)
            .send()
            .await?;

        if !response.status().is_success() {
            bail!("Anthropic API error: {}", extract_error_message(response).await);
        }

        let mut stream = response.bytes_stream();
        let mut buffer = String::new();
        let mut accumulated = String::new();

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res?;
            buffer.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(idx) = buffer.find("\n\n") {
                let event: String = buffer.drain(..idx + 2).collect();
                for line in event.lines() {
                    if let Some(data) = line.strip_prefix("data: ") {
                        let data = data.trim();
                        if let Ok(evt) = serde_json::from_str::<StreamEvent>(data) {
                            if evt.kind == "content_block_delta" {
                                if let Some(text) = evt.delta.and_then(|d| d.text) {
                                    if !text.is_empty() {
                                        accumulated.push_str(&text);
                                        let _ = tx.send(text);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(ProviderResponse { content: accumulated })
    }

    async fn send_with_tools(
        &self,
        messages: &[Message],
        tools: &[ToolDef],
    ) -> Result<AgentResponse> {
        let request = self.build_request(messages, tools, false);

        let response = self
            .client
            .post(API_URL)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("content-type", "application/json")
            .json(&request)
            .send()
            .await?;

        if !response.status().is_success() {
            bail!("Anthropic API error: {}", extract_error_message(response).await);
        }

        let body: ApiResponse = response.json().await?;
        let mut text = String::new();
        let mut tool_calls = Vec::new();
        for block in body.content {
            match block {
                ContentBlockIn::Text { text: t } => text.push_str(&t),
                ContentBlockIn::ToolUse { id, name, input } => {
                    tool_calls.push(ToolCall { id, name, arguments: input });
                }
                ContentBlockIn::Other => {}
            }
        }

        Ok(AgentResponse { text, tool_calls })
    }

    fn name(&self) -> &str {
        "anthropic"
    }

    fn default_model(&self) -> &str {
        &self.model
    }
}
