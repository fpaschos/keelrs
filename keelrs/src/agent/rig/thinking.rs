//! The thinking level that a model call asks for: the declared one, fitted
//! to what Rig's catalog knows of the model.

use std::iter;

use rig_agent::run::RunSpec as RigRunSpec;
use rig_core::catalog::{Catalog as RigCatalog, ReasoningSupport as RigReasoningSupport};
use serde_json::json;

use super::convert::ToRig as _;
use crate::{Model, Thinking};

/// Every level that reasons, lowest first.
const LEVELS: [Thinking; 6] = [
    Thinking::Minimal,
    Thinking::Low,
    Thinking::Medium,
    Thinking::High,
    Thinking::XHigh,
    Thinking::Max,
];

/// Asks in `spec` for the thinking level `asked` of `model`, or for the one
/// nearest to it that the model accepts. Warns when that is another level or
/// none, or when the catalog does not know the model, unless `warned` already.
pub(super) fn ask_for(
    asked: Thinking,
    model: &Model,
    spec: &mut RigRunSpec,
    warned: &mut bool,
) -> Result<(), String> {
    let known = RigCatalog::builtin().resolve(&model.id).ok();
    let known = known.map(|found| found.spec);
    let used = match known {
        Some(known) => accepted(&known.reasoning, asked)?,
        None => Some(asked),
    };
    if (known.is_none() || used != Some(asked)) && !*warned {
        let why = match known {
            Some(_) => "the model does not accept the thinking level",
            None => "the thinking level is sent unchecked: the catalog does not know the model",
        };
        let used = used.map_or_else(|| "none".to_owned(), name);
        tracing::warn!(model = %model.id, asked = %name(asked), %used, "{why}");
        *warned = true;
    }
    let Some(used) = used else { return Ok(()) };
    spec.options.reasoning = Some(used.to_rig()?);
    let adaptive = known.is_some_and(|known| {
        known.provider.vendor() == "anthropic" && known.compat.adaptive_thinking
    });
    if adaptive && used != Thinking::Off {
        // Without it, the newest models return their thinking with no text.
        spec.additional_params = Some(json!({"thinking": {"display": "summarized"}}));
    }
    Ok(())
}

/// The level that a model with `support` gets for `asked`: that one, else the
/// nearest lower one it accepts, else its lowest; `None` when it accepts none.
fn accepted(support: &RigReasoningSupport, asked: Thinking) -> Result<Option<Thinking>, String> {
    if !support.supported() {
        return Ok(None);
    }
    // `Off` is below every level, and never stands in for one.
    let at = LEVELS.iter().position(|level| *level == asked);
    let (lower, higher) = LEVELS.split_at(at.unwrap_or(0));
    for level in iter::once(&asked).chain(lower.iter().rev()).chain(higher) {
        if support.refusal(&level.to_rig()?).is_none() {
            return Ok(Some(*level));
        }
    }
    Ok(None)
}

/// `level` in lower case, as providers spell it.
fn name(level: Thinking) -> String {
    format!("{level:?}").to_lowercase()
}
