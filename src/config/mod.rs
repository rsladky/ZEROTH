use anyhow::{Context, Result};

pub struct Config {
    pub anthropic_api_key: Option<String>,
    pub xai_api_key: Option<String>,
    pub openai_api_key: Option<String>,
    pub groq_api_key: Option<String>,
}

impl Config {
    pub fn from_env() -> Self {
        Self {
            anthropic_api_key: std::env::var("ANTHROPIC_API_KEY").ok(),
            xai_api_key: std::env::var("XAI_API_KEY").ok(),
            openai_api_key: std::env::var("OPENAI_API_KEY").ok(),
            groq_api_key: std::env::var("GROQ_API_KEY").ok(),
        }
    }

    pub fn anthropic_api_key(&self) -> Result<&str> {
        self.anthropic_api_key
            .as_deref()
            .context("ANTHROPIC_API_KEY environment variable not set")
    }

    pub fn xai_api_key(&self) -> Result<&str> {
        self.xai_api_key
            .as_deref()
            .context("XAI_API_KEY environment variable not set")
    }

    pub fn openai_api_key(&self) -> Result<&str> {
        self.openai_api_key
            .as_deref()
            .context("OPENAI_API_KEY environment variable not set")
    }

    pub fn groq_api_key(&self) -> Result<&str> {
        self.groq_api_key
            .as_deref()
            .context("GROQ_API_KEY environment variable not set")
    }
}
