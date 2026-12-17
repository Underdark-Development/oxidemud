use oxide_core::{Entity, World};

thread_local! {
    pub(crate) static CURRENT_SCRIPT_CONTEXT: std::cell::RefCell<Vec<ScriptExecContext>> = const { std::cell::RefCell::new(Vec::new()) };
    pub(crate) static CURRENT_TEST_VARS: std::cell::RefCell<std::collections::HashMap<String, rhai::Dynamic>> = std::cell::RefCell::new(std::collections::HashMap::new());
    pub(crate) static CAPTURED_MESSAGES: std::cell::RefCell<Vec<(Option<Entity>, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn set_test_var(name: impl Into<String>, val: rhai::Dynamic) {
    CURRENT_TEST_VARS.with(|vars| {
        vars.borrow_mut().insert(name.into(), val);
    });
}

pub fn get_test_var(name: &str) -> Option<rhai::Dynamic> {
    CURRENT_TEST_VARS.with(|vars| vars.borrow().get(name).cloned())
}

pub fn clear_test_vars() {
    CURRENT_TEST_VARS.with(|vars| {
        vars.borrow_mut().clear();
    });
}

pub fn record_captured_message(recipient: Option<Entity>, message: impl Into<String>) {
    CAPTURED_MESSAGES.with(|m| {
        m.borrow_mut().push((recipient, message.into()));
    });
}

pub fn get_captured_messages(recipient: Option<Entity>) -> Vec<String> {
    CAPTURED_MESSAGES.with(|m| {
        m.borrow()
            .iter()
            .filter(|(r, _)| match recipient {
                Some(target) => *r == Some(target),
                None => true,
            })
            .map(|(_, msg)| msg.clone())
            .collect()
    })
}

pub fn get_last_captured_message(recipient: Option<Entity>) -> Option<String> {
    CAPTURED_MESSAGES.with(|m| {
        m.borrow()
            .iter()
            .rev()
            .find(|(r, _)| match recipient {
                Some(target) => *r == Some(target),
                None => true,
            })
            .map(|(_, msg)| msg.clone())
    })
}

pub fn clear_captured_messages() {
    CAPTURED_MESSAGES.with(|m| {
        m.borrow_mut().clear();
    });
}

#[derive(Debug, Clone, Copy)]
pub struct ScriptExecContext {
    pub entity: Entity,
    pub actor: Option<Entity>,
    pub target: Option<Entity>,
    pub room: Option<Entity>,
    world_ptr: *mut World,
}

pub struct ScriptContextGuard;

impl Drop for ScriptContextGuard {
    fn drop(&mut self) {
        let is_empty = CURRENT_SCRIPT_CONTEXT.with(|c| {
            let mut stack = c.borrow_mut();
            stack.pop();
            stack.is_empty()
        });
        if is_empty {
            clear_test_vars();
            clear_captured_messages();
        }
    }
}

pub fn current_script_context() -> Option<ScriptExecContext> {
    CURRENT_SCRIPT_CONTEXT.with(|c| c.borrow().last().copied())
}

pub fn update_current_script_context(f: impl FnOnce(&mut ScriptExecContext)) {
    CURRENT_SCRIPT_CONTEXT.with(|c| {
        if let Some(ctx) = c.borrow_mut().last_mut() {
            f(ctx);
        }
    });
}

pub fn push_script_context(
    entity: Entity,
    actor: Option<Entity>,
    target: Option<Entity>,
    world: &mut World,
) -> ScriptContextGuard {
    let active_entity = actor.unwrap_or(entity);
    let room = world
        .query_one::<&oxide_core::Position>(active_entity)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))
        .or_else(|| {
            world
                .query_one::<&oxide_core::Position>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|p| p.room))
        });

    CURRENT_SCRIPT_CONTEXT.with(|c| {
        c.borrow_mut().push(ScriptExecContext {
            entity,
            actor,
            target,
            room,
            world_ptr: world as *mut World,
        });
    });

    ScriptContextGuard
}

pub fn with_current_world<R>(f: impl FnOnce(&mut World) -> R) -> Option<R> {
    // Copy the top context and release the RefCell borrow before invoking `f`,
    // so nested script executions inside `f` can push/pop safely.
    let ctx = current_script_context()?;
    // SAFETY: `world_ptr` is set from a valid `&mut World` in `push_script_context`
    // on the current thread, and popped when `ScriptContextGuard` drops at the end of
    // the script execution scope. Any nested script invocation receives `&mut World`
    // derived from `w` and pushes its own frame onto the stack.
    unsafe {
        let w = &mut *ctx.world_ptr;
        Some(f(w))
    }
}
