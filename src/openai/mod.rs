//! OpenAI wire types and prompt rendering.

pub mod request;
pub mod response;
pub mod prompt;

pub use request::{ChatCompletionRequest, Message, Role};
pub use response::ChatCompletionResponse;
