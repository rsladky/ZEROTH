mod config;
mod message;
mod provider;

use anyhow::{bail, Result};
use clap::Parser;

use config::Config;
use message::Message;
use provider::{
    Provider,
    anthropic::AnthropicProvider,
    openai_compat::OpenAiCompatProvider,
};

#[derive(Parser)]
#[command(name = "zeroth", about = "Agentic CLI — powered by LLMs")]
struct Cli {
    /// Prompt to send to the LLM
    #[arg(long, short)]
    prompt: String,

    /// Provider to use: anthropic, grok, groq, openai
    #[arg(long, default_value = "groq")]
    provider: String,

    /// Model to use (provider-specific default if omitted)
    #[arg(long, short)]
    model: Option<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let config = Config::from_env();

        let provider: Box<dyn Provider> = match cli.provider.as_str() {
        "anthropic" => {
            let model = cli.model.as_deref().unwrap_or("claude-haiku-4-5-20251001");
            Box::new(AnthropicProvider::new(config.anthropic_api_key()?, model))
        }
        "grok" => {
            let model = cli.model.as_deref().unwrap_or("grok-3-mini");
            Box::new(OpenAiCompatProvider::grok(config.xai_api_key()?, model))
        }
        "openai" => {
            let model = cli.model.as_deref().unwrap_or("gpt-4o-mini");
            Box::new(OpenAiCompatProvider::openai(config.openai_api_key()?, model))
        }
        "groq" => {
            let model = cli.model.as_deref().unwrap_or("llama-3.3-70b-versatile");
            Box::new(OpenAiCompatProvider::groq(config.groq_api_key()?, model))
        }
        other => bail!("Unknown provider: {other}. Use: anthropic, grok, groq, openai"),
    };

    let messages = vec![Message::user(cli.prompt)];
    let response = provider.send_message(&messages).await?;

    // 1. Create Conversation with a system prompt
    // 2. Create a rustyline Editor for input
    // 3. Loop:
    //    - rl.readline("zeroth> ")  ← returns Ok(line), Err(Interrupted) for Ctrl+C, Err(Eof) for Ctrl+D
    //    - push the line as a user message
    //    - send conversation.messages() to the provider
    //    - push the response as an assistant message
    //    - print the response
    // 4. On Ctrl+C or Ctrl+D: break and print "Goodbye"

    println!("{}", response.content);

    Ok(())
}
