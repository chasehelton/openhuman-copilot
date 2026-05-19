//! Render an OpenAI-style `messages` array into a single prompt string suitable
//! for the Copilot SDK's `Session::send`.
//!
//! The format is deliberately simple, stable, and machine-friendly so that
//! openhuman-core's prompt-guided tool-call markers survive the round-trip.

use crate::openai::{Message, Role};

/// Render the entire conversation, treating the last user turn as "the actual
/// ask" and everything before it as background context. The Copilot CLI is
/// effectively stateless from our perspective (we create + destroy a session
/// per request), so we have to replay the full history every call.
pub fn render(messages: &[Message]) -> String {
    let mut out = String::with_capacity(2048);

    for m in messages {
        let body = match &m.content {
            Some(c) => c.as_text(),
            None => String::new(),
        };
        if body.is_empty() && !matches!(m.role, Role::Tool) {
            continue;
        }
        match m.role {
            Role::System => {
                out.push_str("[System]\n");
                out.push_str(&body);
                out.push_str("\n\n");
            }
            Role::User => {
                out.push_str("[User]\n");
                out.push_str(&body);
                out.push_str("\n\n");
            }
            Role::Assistant => {
                out.push_str("[Assistant]\n");
                out.push_str(&body);
                out.push_str("\n\n");
            }
            Role::Tool => {
                let label = m
                    .name
                    .as_deref()
                    .or(m.tool_call_id.as_deref())
                    .unwrap_or("tool");
                out.push_str(&format!("[Tool: {label}]\n"));
                out.push_str(&body);
                out.push_str("\n\n");
            }
        }
    }

    // Strip the trailing blank line. Keeps the prompt visually tidy in logs.
    while out.ends_with('\n') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::openai::request::MessageContent;

    fn msg(role: Role, text: &str) -> Message {
        Message {
            role,
            content: Some(MessageContent::Text(text.into())),
            name: None,
            tool_call_id: None,
        }
    }

    #[test]
    fn renders_basic_conversation() {
        let rendered = render(&[
            msg(Role::System, "You are helpful."),
            msg(Role::User, "Hi"),
            msg(Role::Assistant, "Hello!"),
            msg(Role::User, "What's 2+2?"),
        ]);
        let expected = "[System]\nYou are helpful.\n\n[User]\nHi\n\n[Assistant]\nHello!\n\n[User]\nWhat's 2+2?";
        assert_eq!(rendered, expected);
    }

    #[test]
    fn handles_empty_messages() {
        let rendered = render(&[
            msg(Role::System, ""),
            msg(Role::User, "hi"),
        ]);
        assert_eq!(rendered, "[User]\nhi");
    }

    #[test]
    fn tool_message_uses_name_or_id() {
        let mut tool_msg = msg(Role::Tool, "result: 42");
        tool_msg.name = Some("calculator".into());
        let rendered = render(&[
            msg(Role::User, "compute"),
            tool_msg,
        ]);
        assert!(rendered.contains("[Tool: calculator]"));
        assert!(rendered.contains("result: 42"));
    }

    #[test]
    fn flattens_content_parts() {
        let msg_parts = Message {
            role: Role::User,
            content: Some(MessageContent::Parts(vec![
                crate::openai::request::ContentPart::Text { text: "part 1".into() },
                crate::openai::request::ContentPart::Other,
                crate::openai::request::ContentPart::Text { text: "part 2".into() },
            ])),
            name: None,
            tool_call_id: None,
        };
        let rendered = render(&[msg_parts]);
        assert_eq!(rendered, "[User]\npart 1\npart 2");
    }
}
