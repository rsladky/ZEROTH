pub mod anthropic;
pub mod openai_compat;

use anyhow::Result;
use async_trait::async_trait;

use crate::message::Message;

pub struct ProviderResponse {
    pub content: String,
}

#[async_trait]
pub trait Provider: Send + Sync {
    async fn send_message(&self, messages: &[Message]) -> Result<ProviderResponse>;
    fn name(&self) -> &str;
    fn default_model(&self) -> &str;
}
