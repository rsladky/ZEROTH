pub mod app;
mod ui;

use std::io::{stdout, Stdout};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture, Event, EventStream},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use futures_util::StreamExt;
use ratatui::{backend::CrosstermBackend, Terminal};
use tokio::sync::mpsc::{self, UnboundedSender};
use tokio::sync::oneshot;
use tui_textarea::{Input, Key};

use crate::message::{Message, ToolCall};
use crate::provider::{self, Provider};
use crate::session;
use crate::tools::ToolRegistry;
use app::{App, PendingConfirmation};

pub async fn run(mut app: App) -> Result<()> {
    let mut terminal = setup_terminal()?;
    let result = event_loop(&mut terminal, &mut app).await;
    restore_terminal(&mut terminal)?;
    result
}

type Tui = Terminal<CrosstermBackend<Stdout>>;

pub enum TurnEvent {
    StreamChunk(String),
    AssistantTurn {
        text: String,
        tool_calls: Vec<ToolCall>,
    },
    ToolResult {
        id: String,
        output: String,
    },
    ConfirmRequested {
        call: ToolCall,
        reply: oneshot::Sender<bool>,
    },
    Done(Result<(), String>),
}

fn setup_terminal() -> Result<Tui> {
    enable_raw_mode()?;
    let mut out = stdout();
    execute!(out, EnterAlternateScreen, EnableMouseCapture)?;

    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(std::io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
        original_hook(info);
    }));

    Ok(Terminal::new(CrosstermBackend::new(out))?)
}

fn restore_terminal(terminal: &mut Tui) -> Result<()> {
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture)?;
    terminal.show_cursor()?;
    Ok(())
}

async fn event_loop(terminal: &mut Tui, app: &mut App) -> Result<()> {
    let mut events = EventStream::new();
    let (turn_tx, mut turn_rx) = mpsc::unbounded_channel::<TurnEvent>();

    while !app.should_quit {
        terminal.draw(|frame| ui::draw(frame, app))?;

        tokio::select! {
            maybe_event = events.next() => {
                match maybe_event {
                    Some(Ok(event)) => handle_event(app, event, &turn_tx),
                    Some(Err(_)) | None => break,
                }
            }
            Some(turn_ev) = turn_rx.recv() => {
                handle_turn_event(app, turn_ev);
            }
            _ = tokio::time::sleep(Duration::from_millis(100)), if app.in_flight => {
                app.spinner_tick = app.spinner_tick.wrapping_add(1);
            }
        }
    }
    Ok(())
}

fn handle_event(app: &mut App, event: Event, turn_tx: &UnboundedSender<TurnEvent>) {
    let input: Input = event.into();

    if matches!(input, Input { key: Key::Char('c'), ctrl: true, .. }) {
        app.should_quit = true;
        return;
    }

    if app.pending_confirmation.is_some() {
        match input {
            Input { key: Key::Char('y'), .. } | Input { key: Key::Char('Y'), .. } => {
                if let Some(pc) = app.pending_confirmation.take() {
                    let _ = pc.reply.send(true);
                }
            }
            Input { key: Key::Char('n'), .. }
            | Input { key: Key::Char('N'), .. }
            | Input { key: Key::Esc, .. } => {
                if let Some(pc) = app.pending_confirmation.take() {
                    let _ = pc.reply.send(false);
                }
            }
            _ => {}
        }
        return;
    }

    if app.in_flight {
        if matches!(input, Input { key: Key::Esc, .. }) {
            app.status_message = Some("(esc ignored while waiting; ctrl+c to quit)".into());
        }
        return;
    }

    match input {
        Input { key: Key::Esc, .. } => app.should_quit = true,
        Input {
            key: Key::Enter,
            ctrl: false,
            alt: false,
            shift: false,
        } => submit(app, turn_tx),
        input => {
            app.input.input(input);
        }
    }
}

fn submit(app: &mut App, turn_tx: &UnboundedSender<TurnEvent>) {
    let text = app.input.lines().join("\n").trim().to_string();
    if text.is_empty() {
        return;
    }
    app.reset_input();

    if let Some(rest) = text.strip_prefix('/') {
        handle_slash(app, rest);
        return;
    }

    app.conversation.push_user(text);
    persist(app);
    app.status_message = None;
    app.in_flight = true;

    if app.tools_enabled {
        spawn_agent(app, turn_tx.clone());
    } else {
        spawn_stream(app, turn_tx.clone());
    }
}

fn handle_slash(app: &mut App, cmd: &str) {
    let mut parts = cmd.splitn(2, char::is_whitespace);
    let name = parts.next().unwrap_or("");
    let arg = parts.next().unwrap_or("").trim();
    match name {
        "exit" | "quit" => app.should_quit = true,
        "clear" => {
            app.conversation.clear();
            persist(app);
            app.status_message = Some("history cleared".into());
        }
        "system" => {
            if arg.is_empty() {
                app.status_message = Some("usage: /system <prompt>".into());
            } else {
                app.conversation.set_system(arg);
                persist(app);
                app.status_message = Some("system prompt updated".into());
            }
        }
        "model" => {
            if arg.is_empty() {
                app.status_message = Some(format!("current model: {}", app.current_model));
            } else {
                match provider::build(&app.provider_name, arg, &app.config) {
                    Ok(p) => {
                        app.provider = p;
                        app.current_model = arg.to_string();
                        app.session.model = arg.to_string();
                        persist(app);
                        app.status_message = Some(format!("model: {arg}"));
                    }
                    Err(e) => app.status_message = Some(format!("error: {e}")),
                }
            }
        }
        "tools" => match arg {
            "on" => {
                app.tools_enabled = true;
                app.status_message = Some("tools on".into());
            }
            "off" => {
                app.tools_enabled = false;
                app.status_message = Some("tools off (streaming)".into());
            }
            "" => {
                let state = if app.tools_enabled { "on" } else { "off" };
                let names: Vec<String> = app
                    .tools
                    .definitions()
                    .into_iter()
                    .map(|d| d.name)
                    .collect();
                app.status_message = Some(format!("tools {state}: {}", names.join(", ")));
            }
            other => app.status_message = Some(format!("usage: /tools [on|off] (got: {other})")),
        },
        "help" => {
            app.status_message = Some(
                "/clear /system <p> /model <name> /tools [on|off] /help /exit".into(),
            );
        }
        other => app.status_message = Some(format!("unknown: /{other}")),
    }
}

fn spawn_stream(app: &mut App, turn_tx: UnboundedSender<TurnEvent>) {
    app.current_stream = Some(String::new());
    let provider = Arc::clone(&app.provider);
    let messages = app.conversation.messages().to_vec();

    tokio::spawn(async move {
        let (chunk_tx, mut chunk_rx) = mpsc::unbounded_channel::<String>();
        let tx_chunks = turn_tx.clone();
        let forwarder = tokio::spawn(async move {
            while let Some(chunk) = chunk_rx.recv().await {
                let _ = tx_chunks.send(TurnEvent::StreamChunk(chunk));
            }
        });
        let result = provider.stream_message(&messages, chunk_tx).await;
        let _ = forwarder.await;
        let done = match result {
            Ok(_) => Ok(()),
            Err(e) => Err(e.to_string()),
        };
        let _ = turn_tx.send(TurnEvent::Done(done));
    });
}

fn spawn_agent(app: &mut App, turn_tx: UnboundedSender<TurnEvent>) {
    let provider = Arc::clone(&app.provider);
    let tools = Arc::clone(&app.tools);
    let messages = app.conversation.messages().to_vec();

    tokio::spawn(async move {
        let result = run_agent_loop(provider, tools, messages, turn_tx.clone()).await;
        let done = result.map_err(|e| e.to_string());
        let _ = turn_tx.send(TurnEvent::Done(done));
    });
}

async fn run_agent_loop(
    provider: Arc<dyn Provider>,
    tools: Arc<ToolRegistry>,
    initial: Vec<Message>,
    tx: UnboundedSender<TurnEvent>,
) -> Result<()> {
    let defs = tools.definitions();
    let mut local = initial;
    loop {
        let response = provider.send_with_tools(&local, &defs).await?;

        let _ = tx.send(TurnEvent::AssistantTurn {
            text: response.text.clone(),
            tool_calls: response.tool_calls.clone(),
        });

        if response.tool_calls.is_empty() {
            local.push(Message::assistant(response.text));
            return Ok(());
        }

        local.push(Message::assistant_with_tools(
            response.text.clone(),
            response.tool_calls.clone(),
        ));

        for call in &response.tool_calls {
            let needs_confirm = tools
                .get(&call.name)
                .map(|t| t.requires_confirmation())
                .unwrap_or(false);

            let proceed = if needs_confirm {
                let (reply_tx, reply_rx) = oneshot::channel();
                let _ = tx.send(TurnEvent::ConfirmRequested {
                    call: call.clone(),
                    reply: reply_tx,
                });
                reply_rx.await.unwrap_or(false)
            } else {
                true
            };

            let output = if !proceed {
                "user declined to run this tool".to_string()
            } else {
                match tools.run(&call.name, call.arguments.clone()).await {
                    Ok(s) => s,
                    Err(e) => format!("error: {e}"),
                }
            };

            let _ = tx.send(TurnEvent::ToolResult {
                id: call.id.clone(),
                output: output.clone(),
            });

            local.push(Message::tool_result(&call.id, output));
        }
    }
}

fn handle_turn_event(app: &mut App, event: TurnEvent) {
    match event {
        TurnEvent::StreamChunk(text) => {
            if let Some(buf) = app.current_stream.as_mut() {
                buf.push_str(&text);
            }
        }
        TurnEvent::AssistantTurn { text, tool_calls } => {
            if tool_calls.is_empty() {
                app.conversation.push_assistant(text);
            } else {
                app.conversation
                    .push(Message::assistant_with_tools(text, tool_calls));
            }
            persist(app);
        }
        TurnEvent::ToolResult { id, output } => {
            app.conversation.push(Message::tool_result(&id, output));
            persist(app);
        }
        TurnEvent::ConfirmRequested { call, reply } => {
            app.pending_confirmation = Some(PendingConfirmation { call, reply });
        }
        TurnEvent::Done(result) => {
            app.in_flight = false;
            if let Some(text) = app.current_stream.take() {
                if !text.is_empty() && result.is_ok() {
                    app.conversation.push_assistant(text);
                    persist(app);
                }
            }
            match result {
                Ok(()) => {
                    app.status_message = None;
                }
                Err(e) => {
                    app.status_message = Some(format!("error: {e}"));
                }
            }
            app.refresh_sessions();
        }
    }
}

fn persist(app: &mut App) {
    app.session.messages = app.conversation.messages().to_vec();
    app.session.touch();
    if let Err(e) = session::save(&app.session) {
        app.status_message = Some(format!("save failed: {e}"));
    }
}
