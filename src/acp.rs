//! ACP consumer prototype: folds agent `session/update` events into a
//! transcript and draws it with egui. The events arrive already parsed, since
//! this crate has no JSON parser, and nothing here connects to an agent. It is
//! not wired into the plugin entry point.

use egui::{Color32, RichText};

/// The subset of ACP `session/update` payloads the transcript shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionUpdate {
    /// A chunk of the user's prompt echoed back by the agent.
    UserChunk(String),
    /// A chunk of the agent's reply.
    AgentChunk(String),
    /// A tool call started by the agent.
    ToolCall { title: String },
    /// A tool call finished, with its status text.
    ToolDone { title: String, status: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    User(String),
    Agent(String),
    Tool {
        title: String,
        status: Option<String>,
    },
}

/// Ordered transcript. Consecutive text chunks of the same speaker merge into
/// one entry, so streamed replies read as one message.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Transcript {
    pub entries: Vec<Entry>,
}

impl Transcript {
    pub fn apply(&mut self, update: SessionUpdate) {
        match update {
            SessionUpdate::UserChunk(text) => self.append_text(text, true),
            SessionUpdate::AgentChunk(text) => self.append_text(text, false),
            SessionUpdate::ToolCall { title } => {
                self.entries.push(Entry::Tool {
                    title,
                    status: None,
                });
            }
            SessionUpdate::ToolDone { title, status } => {
                // Mark the most recent open call with this title as done;
                // otherwise record it as a new finished entry.
                let open = self.entries.iter_mut().rev().find(
                    |entry| matches!(entry, Entry::Tool { title: t, status: None } if *t == title),
                );
                match open {
                    Some(Entry::Tool { status: slot, .. }) => *slot = Some(status),
                    _ => self.entries.push(Entry::Tool {
                        title,
                        status: Some(status),
                    }),
                }
            }
        }
    }

    fn append_text(&mut self, text: String, user: bool) {
        match self.entries.last_mut() {
            Some(Entry::User(buf)) if user => buf.push_str(&text),
            Some(Entry::Agent(buf)) if !user => buf.push_str(&text),
            _ => self.entries.push(if user {
                Entry::User(text)
            } else {
                Entry::Agent(text)
            }),
        }
    }
}

/// Draw the transcript in a scroll area.
pub fn show(ui: &mut egui::Ui, transcript: &Transcript) {
    egui::ScrollArea::vertical()
        .stick_to_bottom(true)
        .show(ui, |ui| {
            for entry in &transcript.entries {
                match entry {
                    Entry::User(text) => {
                        ui.label(RichText::new(text).strong());
                    }
                    Entry::Agent(text) => {
                        ui.label(text);
                    }
                    Entry::Tool { title, status } => {
                        let (label, color) = match status {
                            Some(s) => (format!("[tool] {title}: {s}"), Color32::GRAY),
                            None => (format!("[tool] {title} ..."), Color32::LIGHT_BLUE),
                        };
                        ui.label(RichText::new(label).color(color));
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streamed_agent_chunks_merge() {
        let mut t = Transcript::default();
        t.apply(SessionUpdate::UserChunk("hi".into()));
        t.apply(SessionUpdate::AgentChunk("Hel".into()));
        t.apply(SessionUpdate::AgentChunk("lo".into()));
        assert_eq!(
            t.entries,
            [Entry::User("hi".into()), Entry::Agent("Hello".into())]
        );
    }

    #[test]
    fn tool_done_closes_the_open_call() {
        let mut t = Transcript::default();
        t.apply(SessionUpdate::ToolCall {
            title: "read".into(),
        });
        t.apply(SessionUpdate::ToolDone {
            title: "read".into(),
            status: "ok".into(),
        });
        assert_eq!(
            t.entries,
            [Entry::Tool {
                title: "read".into(),
                status: Some("ok".into())
            }]
        );
    }

    #[test]
    fn orphan_tool_done_is_recorded() {
        let mut t = Transcript::default();
        t.apply(SessionUpdate::ToolDone {
            title: "write".into(),
            status: "failed".into(),
        });
        assert_eq!(
            t.entries,
            [Entry::Tool {
                title: "write".into(),
                status: Some("failed".into())
            }]
        );
    }
}
