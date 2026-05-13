use anyhow::{bail, Result};
use async_trait::async_trait;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;

use crate::message::{Message, Role, ToolCall};
use crate::tools::{AgentResponse, ToolDef};
use super::{Provider, ProviderResponse};

pub struct OpenAiCompatProvider {
    api_key: String,
    model: String,
    base_url: String,
    client: reqwest::Client,
}

impl OpenAiCompatProvider {
    pub fn new(
        api_key: impl Into<String>,
        model: impl Into<String>,
        base_url: impl Into<String>,
    ) -> Self {
        Self {
            api_key: api_key.into(),
            model: model.into(),
            base_url: base_url.into(),
            client: reqwest::Client::new(),
        }
    }

    pub fn grok(api_key: impl Into<String>, model: impl Into<String>) -> Self {
        Self::new(api_key, model, "https://api.x.ai/v1")
    }

    pub fn openai(api_key: impl Into<String>, model: impl Into<String>) -> Self {
        Self::new(api_key, model, "https://api.openai.com/v1")
    }

    pub fn groq(api_key: impl Into<String>, model: impl Into<String>) -> Self {
        Self::new(api_key, model, "https://api.groq.com/openai/v1")
    }

    fn build_messages(&self, messages: &[Message]) -> Vec<ApiMessage> {
        messages.iter().map(to_api_message).collect()
    }

    fn build_request(
        &self,
        messages: &[Message],
        tools: &[ToolDef],
        stream: bool,
    ) -> ApiRequest {
        let api_tools = tools
            .iter()
            .map(|t| ApiTool {
                kind: "function",
                function: ApiFunctionDef {
                    name: t.name.clone(),
                    description: t.description.clone(),
                    parameters: t.input_schema.clone(),
                },
            })
            .collect();

        ApiRequest {
            model: self.model.clone(),
            messages: self.build_messages(messages),
            tools: api_tools,
            stream,
        }
    }
}

fn to_api_message(m: &Message) -> ApiMessage {
    let role = match m.role {
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::System => "system",
        Role::Tool => "tool",
    };

    let tool_calls: Vec<ApiToolCall> = m
        .tool_calls
        .iter()
        .map(|c| ApiToolCall {
            id: c.id.clone(),
            kind: "function",
            function: ApiFunctionCall {
                name: c.name.clone(),
                arguments: serde_json::to_string(&c.arguments).unwrap_or_else(|_| "{}".to_string()),
            },
        })
        .collect();

    ApiMessage {
        role,
        content: m.content.clone(),
        tool_calls,
        tool_call_id: m.tool_call_id.clone(),
    }
}

#[derive(Serialize)]
struct ApiMessage {
    role: &'static str,
    content: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tool_calls: Vec<ApiToolCall>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<String>,
}

#[derive(Serialize)]
struct ApiToolCall {
    id: String,
    #[serde(rename = "type")]
    kind: &'static str,
    function: ApiFunctionCall,
}

#[derive(Serialize)]
struct ApiFunctionCall {
    name: String,
    arguments: String,
}

#[derive(Serialize)]
struct ApiTool {
    #[serde(rename = "type")]
    kind: &'static str,
    function: ApiFunctionDef,
}

#[derive(Serialize)]
struct ApiFunctionDef {
    name: String,
    description: String,
    parameters: Value,
}

#[derive(Serialize)]
struct ApiRequest {
    model: String,
    messages: Vec<ApiMessage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tools: Vec<ApiTool>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    stream: bool,
}

#[derive(Deserialize)]
struct ApiResponse {
    #[serde(default)]
    choices: Vec<Choice>,
    #[serde(default)]
    error: Option<ApiError>,
}

#[derive(Deserialize)]
struct Choice {
    message: ChoiceMessage,
}

#[derive(Deserialize, Default)]
struct ChoiceMessage {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    tool_calls: Vec<RespToolCall>,
}

#[derive(Deserialize)]
struct RespToolCall {
    id: String,
    function: RespFunctionCall,
}

#[derive(Deserialize)]
struct RespFunctionCall {
    name: String,
    arguments: String,
}

#[derive(Deserialize)]
struct ApiError {
    message: String,
}

#[derive(Deserialize)]
struct StreamChunk {
    #[serde(default)]
    choices: Vec<StreamChoice>,
}

#[derive(Deserialize)]
struct StreamChoice {
    #[serde(default)]
    delta: StreamDelta,
}

#[derive(Deserialize, Default)]
struct StreamDelta {
    #[serde(default)]
    content: Option<String>,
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
impl Provider for OpenAiCompatProvider {
    async fn send_message(&self, messages: &[Message]) -> Result<ProviderResponse> {
        let request = self.build_request(messages, &[], false);
        let url = format!("{}/chat/completions", self.base_url);
        let response = self
            .client
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("content-type", "application/json")
            .json(&request)
            .send()
            .await?;

        if !response.status().is_success() {
            bail!("API error: {}", extract_error_message(response).await);
        }

        let body: ApiResponse = response.json().await?;
        let text = body
            .choices
            .into_iter()
            .next()
            .and_then(|c| c.message.content)
            .unwrap_or_default();

        Ok(ProviderResponse { content: text })
    }

    async fn stream_message(
        &self,
        messages: &[Message],
        tx: UnboundedSender<String>,
    ) -> Result<ProviderResponse> {
        let request = self.build_request(messages, &[], true);
        let url = format!("{}/chat/completions", self.base_url);
        let response = self
            .client
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("content-type", "application/json")
            .json(&request)
            .send()
            .await?;

        if !response.status().is_success() {
            bail!("API error: {}", extract_error_message(response).await);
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
                        if data == "[DONE]" {
                            continue;
                        }
                        if let Ok(chunk) = serde_json::from_str::<StreamChunk>(data) {
                            if let Some(text) = chunk
                                .choices
                                .into_iter()
                                .next()
                                .and_then(|c| c.delta.content)
                            {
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

        Ok(ProviderResponse { content: accumulated })
    }

    async fn send_with_tools(
        &self,
        messages: &[Message],
        tools: &[ToolDef],
    ) -> Result<AgentResponse> {
        let request = self.build_request(messages, tools, false);
        let url = format!("{}/chat/completions", self.base_url);
        let response = self
            .client
            .post(&url)
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("content-type", "application/json")
            .json(&request)
            .send()
            .await?;

        if !response.status().is_success() {
            bail!("API error: {}", extract_error_message(response).await);
        }

        let body: ApiResponse = response.json().await?;
        let choice = body.choices.into_iter().next().unwrap_or(Choice {
            message: ChoiceMessage::default(),
        });

        let text = choice.message.content.unwrap_or_default();
        let tool_calls = choice
            .message
            .tool_calls
            .into_iter()
            .map(|c| ToolCall {
                id: c.id,
                name: c.function.name,
                arguments: serde_json::from_str(&c.function.arguments)
                    .unwrap_or(Value::Object(Default::default())),
            })
            .collect();

        Ok(AgentResponse { text, tool_calls })
    }

    fn name(&self) -> &str {
        "openai-compat"
    }

    fn default_model(&self) -> &str {
        &self.model
    }
}
