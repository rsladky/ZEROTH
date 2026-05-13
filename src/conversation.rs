use crate::message::{Message, Role};   

pub struct Conversation {
    messages: Vec<Message>,
}

impl Conversation {
    pub fn new(system_prompt: impl Into<String>) -> Self {
        Self {
            messages: vec![Message::system(system_prompt)],
        }
    }

    pub fn from_messages(messages: Vec<Message>) -> Self {
        Self { messages }
    }

    pub fn push_user(&mut self, content: String) {
        self.messages.push(Message::user(content));
    }

    pub fn push_assistant(&mut self, content: String) {
        self.messages.push(Message::assistant(content));
    }

    pub fn push(&mut self, message: Message) {
        self.messages.push(message);
    }

    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    pub fn clear(&mut self) {
        self.messages.retain(|m| m.role == Role::System);
    }

    pub fn set_system(&mut self, content: impl Into<String>) {
        let content = content.into();
        if let Some(first) = self.messages.first_mut() {
            if first.role == Role::System {
                first.content = content;
                return;
            }
        }
        self.messages.insert(0, Message::system(content));
    }
}
