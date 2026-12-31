//! What a client sends, as keelrs reads it.

use agent_client_protocol::Error;
use agent_client_protocol::v1::schema::{
    ContentBlock, SessionConfigOptionValue, SetSessionConfigOptionRequest, SystemPrompt,
    SystemPromptMode,
};
use keelrs::Thinking;
use serde_json::json;

use super::{EFFORT, refused};

/// The instructions in `prompt`; empty when the client sent none.
pub(crate) fn instructions_from_acp(prompt: Option<&SystemPrompt>) -> Result<String, Error> {
    match prompt {
        None => Ok(String::new()),
        Some(prompt) if prompt.mode == SystemPromptMode::Append => text_from_acp(&prompt.content),
        Some(_) => Err(refused("only the systemPrompt mode `append` is supported")),
    }
}

/// `blocks` as one text, a linked resource as a Markdown link.
pub(crate) fn text_from_acp(blocks: &[ContentBlock]) -> Result<String, Error> {
    let texts: Vec<String> = blocks
        .iter()
        .map(|block| match block {
            ContentBlock::Text(text) => Ok(text.text.clone()),
            ContentBlock::ResourceLink(link) => Ok(format!("[{}]({})", link.name, link.uri)),
            _ => Err(refused("only text and resource links are supported")),
        })
        .collect::<Result<_, _>>()?;
    Ok(texts.join("\n"))
}

/// The thinking level that `set` asks for: the only option there is.
pub(crate) fn thinking_from_acp(set: &SetSessionConfigOptionRequest) -> Result<Thinking, Error> {
    if set.config_id.0.as_ref() != EFFORT {
        return Err(refused(format!("no session option {}", set.config_id)));
    }
    match &set.value {
        SessionConfigOptionValue::ValueId { value } => serde_json::from_value(json!(value))
            .map_err(|_| refused(format!("no thinking level {value}"))),
        _ => Err(refused("the thinking level is a name")),
    }
}
