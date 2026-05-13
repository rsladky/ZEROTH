pub mod anthropic;
pub mod openai_compat;

use std::sync::Arc;

use anyhow::{bail, Result};
use async_trait::async_trait;
use tokio::sync::mpsc::UnboundedSender;

use crate::config::Config;
use crate::message::Message;
use crate::tools::{AgentResponse, ToolDef};

use anthropic::AnthropicProvider;
use openai_compat::OpenAiCompatProvider;

pub fn default_model(name: &str) -> Option<&'static str> {
    match name {
        "anthropic" => Some("claude-haiku-4-5-20251001"),
        "grok" => Some("grok-3-mini"),
        "openai" => Some("gpt-4o-mini"),
        "groq" => Some("llama-3.3-70b-versatile"),
        _ => None,
    }
}

pub fn build(name: &str, model: &str, config: &Config) -> Result<Arc<dyn Provider>> {
    Ok(match name {
        "anthropic" => Arc::new(AnthropicProvider::new(config.anthropic_api_key()?, model)),
        "grok" => Arc::new(OpenAiCompatProvider::grok(config.xai_api_key()?, model)),
        "openai" => Arc::new(OpenAiCompatProvider::openai(config.openai_api_key()?, model)),
        "groq" => Arc::new(OpenAiCompatProvider::groq(config.groq_api_key()?, model)),
        other => bail!("Unknown provider: {other}. Use: anthropic, grok, groq, openai"),
    })
}

pub struct ProviderResponse {
    pub content: String,
}

#[async_trait]
pub trait Provider: Send + Sync {
    async fn send_message(&self, messages: &[Message]) -> Result<ProviderResponse>;

    /// Stream the response. Chunks are sent via `tx` as they arrive; the full
    /// accumulated text is returned on completion.
    async fn stream_message(
        &self,
        messages: &[Message],
        tx: UnboundedSender<String>,
    ) -> Result<ProviderResponse>;

    /// Send a message with tool definitions available. Returns assistant text
    /// and any tool calls the model requested.
    async fn send_with_tools(
        &self,
        messages: &[Message],
        tools: &[ToolDef],
    ) -> Result<AgentResponse>;

    fn name(&self) -> &str;
    fn default_model(&self) -> &str;
}
