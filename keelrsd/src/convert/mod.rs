//! Between keelrs and ACP: `<type>_to_acp` converts what keelrs records
//! (`to_acp.rs`), `<type>_from_acp` what a client sends (`from_acp.rs`). Here is
//! what has no direction.

use agent_client_protocol::v1::schema::SessionId;
use agent_client_protocol::{Error, ErrorCode, JsonRpcRequest, JsonRpcResponse};
use serde::{Deserialize, Serialize};

mod from_acp;
mod to_acp;

pub(crate) use from_acp::{instructions_from_acp, text_from_acp, thinking_from_acp};
pub(crate) use to_acp::{event_to_acp, settled_to_acp, thinking_to_acp};

/// The id of the session option for the thinking level.
const EFFORT: &str = "effort";

/// `session/set_model`: not in the ACP schema, but clients such as agent-shell
/// send it to an agent that lists no models.
#[derive(Debug, Clone, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "session/set_model", response = SetModelResponse)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SetModelRequest {
    pub(crate) session_id: SessionId,
    pub(crate) model_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonRpcResponse)]
pub(crate) struct SetModelResponse {}

/// An error whose message a client shows its user.
#[expect(clippy::needless_pass_by_value, reason = "`map_err` gives it a value")]
pub(crate) fn failed(reason: impl ToString) -> Error {
    Error::new(ErrorCode::INTERNAL_ERROR, reason.to_string())
}

/// A request keelrsd cannot take, and why.
#[expect(clippy::needless_pass_by_value, reason = "`map_err` gives it a value")]
pub(crate) fn refused(reason: impl ToString) -> Error {
    Error::new(ErrorCode::INVALID_PARAMS, reason.to_string())
}
