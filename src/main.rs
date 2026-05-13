mod config;
mod conversation;
mod message;
mod provider;
mod session;
mod tools;
mod tui;

use std::sync::Arc;

use anyhow::Result;
use clap::{Parser, Subcommand};

use config::Config;
use conversation::Conversation;
use message::Message;
use session::Session;
use tools::ToolRegistry;
use tui::app::App;

#[derive(Parser)]
#[command(name = "zeroth", about = "Agentic CLI — powered by LLMs")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// Prompt for one-shot mode (skips TUI)
    #[arg(long, short)]
    prompt: Option<String>,

    /// Provider to use: anthropic, grok, groq, openai
    #[arg(long, default_value = "groq")]
    provider: String,

    /// Model to use (provider-specific default if omitted)
    #[arg(long, short)]
    model: Option<String>,

    /// System prompt
    #[arg(long, short, default_value = "You are a helpful assistant.")]
    system: String,

    /// Disable tools (streaming chat only)
    #[arg(long)]
    no_tools: bool,
}

#[derive(Subcommand)]
enum Command {
    /// List saved sessions
    List,
    /// Resume a saved session by id
    Resume { id: String },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let config = Arc::new(Config::from_env());

    match cli.command {
        Some(Command::List) => {
            print_sessions();
            return Ok(());
        }
        Some(Command::Resume { id }) => {
            return resume_in_tui(&id, config, cli.no_tools).await;
        }
        None => {}
    }

    let model = match cli.model.clone() {
        Some(m) => m,
        None => provider::default_model(&cli.provider)
            .ok_or_else(|| anyhow::anyhow!("Unknown provider: {}. Use: anthropic, grok, groq, openai", cli.provider))?
            .to_string(),
    };

    let p = provider::build(&cli.provider, &model, &config)?;

    if let Some(prompt) = cli.prompt {
        let messages = vec![Message::system(&cli.system), Message::user(prompt)];
        let response = p.send_message(&messages).await?;
        println!("{}", response.content);
        return Ok(());
    }

    let conversation = Conversation::new(cli.system);
    let session = Session::new(&cli.provider, &model);
    let tools = Arc::new(ToolRegistry::with_builtins());

    let app = App::new(
        config,
        p,
        cli.provider,
        model,
        conversation,
        session,
        tools,
        !cli.no_tools,
    );
    tui::run(app).await
}

fn print_sessions() {
    match session::list() {
        Ok(sessions) => {
            if sessions.is_empty() {
                println!("(no sessions yet)");
                return;
            }
            for s in sessions {
                println!(
                    "{}  {} {}  {} msgs  {}",
                    s.id, s.provider, s.model, s.message_count, s.preview
                );
            }
        }
        Err(e) => eprintln!("error: {e}"),
    }
}

async fn resume_in_tui(id: &str, config: Arc<Config>, no_tools: bool) -> Result<()> {
    let session = session::load(id)?;
    let p = provider::build(&session.provider, &session.model, &config)?;
    let conversation = Conversation::from_messages(session.messages.clone());
    let provider_name = session.provider.clone();
    let model = session.model.clone();
    let tools = Arc::new(ToolRegistry::with_builtins());

    let app = App::new(
        config,
        p,
        provider_name,
        model,
        conversation,
        session,
        tools,
        !no_tools,
    );
    tui::run(app).await
}
