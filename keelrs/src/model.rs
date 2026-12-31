//! The model an agent declares with [`AgentContext::use_model`](crate::AgentContext::use_model).
//!
//! Plain data: the `provider/model` id and an optional thinking level. keelrs
//! connects it through Rig inside a private module, so no Rig type appears here.

use serde::{Deserialize, Serialize};

/// A model to call, as `provider/model` (e.g. `anthropic/claude-sonnet-5-5`).
///
/// The id passes unchanged to Rig's built-in catalog; its key comes from the
/// environment (e.g. `ANTHROPIC_API_KEY`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// `provider/model`, passed unchanged to Rig.
    pub id: String,
    /// How much the model reasons; `None` sends nothing, so the model's own default applies.
    pub thinking: Option<Thinking>,
}

impl Model {
    /// The model `id`, as `provider/model`, with no thinking level set.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            thinking: None,
        }
    }

    /// Sets the thinking level.
    #[must_use]
    pub fn thinking(mut self, thinking: Thinking) -> Self {
        self.thinking = Some(thinking);
        self
    }
}

impl From<&str> for Model {
    fn from(id: &str) -> Self {
        Self::new(id)
    }
}

impl From<String> for Model {
    fn from(id: String) -> Self {
        Self::new(id)
    }
}

/// How much a model reasons before it answers, as Flue's `thinkingLevel`.
///
/// A model that does not accept the level gets the nearest lower one that it
/// accepts, else its lowest. One that takes no level, or does not reason, gets
/// none. The log then has one warning for the dispatch. A level of a model that
/// Rig's catalog does not know is sent as it is, with a warning too.
///
/// There is no token-budget level: Anthropic turns thinking off for a manual
/// budget after a tool turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Thinking {
    /// No reasoning; the lowest level on a model that cannot turn it off.
    Off,
    /// The least reasoning the model offers.
    Minimal,
    /// Low effort.
    Low,
    /// Medium effort.
    Medium,
    /// High effort.
    High,
    /// Extra-high effort.
    #[serde(rename = "xhigh")]
    XHigh,
    /// The most reasoning the model offers.
    Max,
}
