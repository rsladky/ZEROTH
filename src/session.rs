use std::path::PathBuf;

use anyhow::{Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::message::{Message, Role};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub created_at: String,
    pub updated_at: String,
    pub provider: String,
    pub model: String,
    pub messages: Vec<Message>,
}

impl Session {
    pub fn new(provider: impl Into<String>, model: impl Into<String>) -> Self {
        let now = Utc::now();
        let suffix = (now.timestamp_subsec_nanos() & 0xFFFF) as u16;
        let id = format!("{}-{:04x}", now.format("%Y%m%d-%H%M%S"), suffix);
        Self {
            id,
            created_at: now.to_rfc3339(),
            updated_at: now.to_rfc3339(),
            provider: provider.into(),
            model: model.into(),
            messages: Vec::new(),
        }
    }

    pub fn touch(&mut self) {
        self.updated_at = Utc::now().to_rfc3339();
    }
}

pub struct SessionSummary {
    pub id: String,
    pub updated_at: String,
    pub provider: String,
    pub model: String,
    pub message_count: usize,
    pub preview: String,
}

pub fn sessions_dir() -> Result<PathBuf> {
    let home = dirs::home_dir().context("could not locate home directory")?;
    let dir = home.join(".zeroth").join("sessions");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn save(session: &Session) -> Result<()> {
    let dir = sessions_dir()?;
    let path = dir.join(format!("{}.json", session.id));
    let json = serde_json::to_string_pretty(session)?;
    std::fs::write(path, json)?;
    Ok(())
}

pub fn load(id: &str) -> Result<Session> {
    let path = sessions_dir()?.join(format!("{id}.json"));
    let json = std::fs::read_to_string(&path)
        .with_context(|| format!("could not read {}", path.display()))?;
    Ok(serde_json::from_str(&json)?)
}

pub fn list() -> Result<Vec<SessionSummary>> {
    let dir = sessions_dir()?;
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let json = match std::fs::read_to_string(&path) {
            Ok(j) => j,
            Err(_) => continue,
        };
        if let Ok(s) = serde_json::from_str::<Session>(&json) {
            let preview = s
                .messages
                .iter()
                .find(|m| m.role == Role::User)
                .map(|m| m.content.chars().take(60).collect::<String>())
                .unwrap_or_default();
            out.push(SessionSummary {
                id: s.id,
                updated_at: s.updated_at,
                provider: s.provider,
                model: s.model,
                message_count: s.messages.len(),
                preview,
            });
        }
    }
    out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(out)
}
