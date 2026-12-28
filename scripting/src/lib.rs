#![forbid(unsafe_code)]

pub mod bindings;
pub mod bridge;
pub mod context;
pub mod engine;
#[cfg(test)]
mod tests;

pub use context::{ScriptContextGuard, ScriptExecContext, push_script_context, with_current_world};
pub use engine::{ScriptEngine, TestBlock, construct_test_script, parse_test_blocks, strip_tests};

use oxide_core::{Entity, World};
use std::sync::OnceLock;

type AwardXpCallback = Box<dyn Fn(&mut World, Entity) -> Vec<String> + Send + Sync + 'static>;

static AWARD_XP_CALLBACK: OnceLock<AwardXpCallback> = OnceLock::new();

pub fn register_award_xp_callback(
    cb: impl Fn(&mut World, Entity) -> Vec<String> + Send + Sync + 'static,
) {
    let _ = AWARD_XP_CALLBACK.set(Box::new(cb));
}

pub(crate) fn trigger_award_xp(world: &mut World, entity: Entity) -> Vec<String> {
    AWARD_XP_CALLBACK
        .get()
        .map(|cb| cb(world, entity))
        .unwrap_or_default()
}

#[derive(Debug, Clone)]
pub struct TestResult {
    pub name: String,
    pub success: bool,
    pub error: Option<String>,
}
