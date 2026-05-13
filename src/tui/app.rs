use std::sync::Arc;

use tokio::sync::oneshot;
use tui_textarea::TextArea;

use crate::config::Config;
use crate::conversation::Conversation;
use crate::message::ToolCall;
use crate::provider::Provider;
use crate::session::Session;
use crate::session::SessionSummary;
use crate::tools::ToolRegistry;

pub struct PendingConfirmation {
    pub call: ToolCall,
    pub reply: oneshot::Sender<bool>,
}

pub struct App {
    pub config: Arc<Config>,
    pub provider: Arc<dyn Provider>,
    pub provider_name: String,
    pub current_model: String,
    pub conversation: Conversation,
    pub session: Session,
    pub tools: Arc<ToolRegistry>,
    pub tools_enabled: bool,
    pub input: TextArea<'static>,
    pub should_quit: bool,
    pub in_flight: bool,
    pub current_stream: Option<String>,
    pub pending_confirmation: Option<PendingConfirmation>,
    pub status_message: Option<String>,
    pub spinner_tick: u8,
    pub sessions_cache: Vec<SessionSummary>,
}

impl App {
    pub fn new(
        config: Arc<Config>,
        provider: Arc<dyn Provider>,
        provider_name: impl Into<String>,
        current_model: impl Into<String>,
        conversation: Conversation,
        session: Session,
        tools: Arc<ToolRegistry>,
        tools_enabled: bool,
    ) -> Self {
        let sessions_cache = crate::session::list().unwrap_or_default();
        Self {
            config,
            provider,
            provider_name: provider_name.into(),
            current_model: current_model.into(),
            conversation,
            session,
            tools,
            tools_enabled,
            input: fresh_input(),
            should_quit: false,
            in_flight: false,
            current_stream: None,
            pending_confirmation: None,
            status_message: None,
            spinner_tick: 0,
            sessions_cache,
        }
    }

    pub fn reset_input(&mut self) {
        self.input = fresh_input();
    }

    pub fn refresh_sessions(&mut self) {
        self.sessions_cache = crate::session::list().unwrap_or_default();
    }
}

fn fresh_input() -> TextArea<'static> {
    let mut input = TextArea::default();
    input.set_placeholder_text("type a message · / for commands · enter to send · esc to quit");
    input
}

pub const SPINNER_FRAMES: &[char] = &['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
