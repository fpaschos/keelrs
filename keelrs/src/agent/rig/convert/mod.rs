//! The one converter between Rig's types and keelrs's, both ways (ADR 0004
//! rule 4).
//!
//! The convention:
//!
//! - [`ToEvent`] converts a Rig value to keelrs's (`to_event.rs`); [`ToRig`]
//!   converts a keelrs value to Rig's (`to_rig.rs`). Every conversion between
//!   the two in `agent::rig` lives in one of those files.
//! - `Option` and slices convert through their items, so `message.content.to_event()?`
//!   converts every block.
//! - Field by field, by hand, never through serde: a Rig rename breaks the
//!   build. Serde only rebuilds what Rig gives no constructor for
//!   (fingerprints, Rig-issued call ids).
//! - A Rig type is imported as `Rig…`; a keelrs type keeps its name.
//! - A conversion is a function, `<type>_to_event` or `<type>_to_rig`, when
//!   it needs input from outside its value (`tool_result_to_rig(result, id)`),
//!   maps one value to many (`user_to_events`), moves a large value
//!   (`called_to_rig`), or starts from a plain type that only the name explains
//!   (`tool_name_to_rig(&str)`).
//! - What a caller measures (`usage`, `elapsed_ms`, `failure`) is not in the
//!   Rig value: the caller sets it over `.to_event()` with struct update.
//! - On a Rig upgrade, check `rig_core::message` for new fields:
//!   `#[non_exhaustive]` hides them from the build, and they are not stored.
//!
//! Rig to event fails on content keelrs does not keep (image, audio, video,
//! document); event to Rig fails on a stored value Rig refuses, such as a
//! fingerprint that is not 16 hex digits.

use std::time::Duration;

mod to_event;
mod to_rig;

pub(super) use to_event::user_to_events;
pub(super) use to_rig::{called_to_rig, tool_name_to_rig, tool_result_to_rig};

/// A Rig value as keelrs keeps it.
pub(super) trait ToEvent {
    type Output;
    fn to_event(&self) -> Result<Self::Output, String>;
}

/// A keelrs value as Rig takes it.
pub(super) trait ToRig {
    type Output;
    fn to_rig(&self) -> Result<Self::Output, String>;
}

impl<T: ToEvent> ToEvent for Option<T> {
    type Output = Option<T::Output>;
    fn to_event(&self) -> Result<Self::Output, String> {
        self.as_ref().map(T::to_event).transpose()
    }
}

impl<T: ToEvent> ToEvent for [T] {
    type Output = Vec<T::Output>;
    fn to_event(&self) -> Result<Self::Output, String> {
        self.iter().map(T::to_event).collect()
    }
}

impl<T: ToRig> ToRig for Option<T> {
    type Output = Option<T::Output>;
    fn to_rig(&self) -> Result<Self::Output, String> {
        self.as_ref().map(T::to_rig).transpose()
    }
}

impl<T: ToRig> ToRig for [T] {
    type Output = Vec<T::Output>;
    fn to_rig(&self) -> Result<Self::Output, String> {
        self.iter().map(T::to_rig).collect()
    }
}

/// Whole milliseconds, saturating at `u64::MAX`.
pub(super) fn millis(elapsed: Duration) -> u64 {
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}
