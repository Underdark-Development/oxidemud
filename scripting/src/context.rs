use oxide_core::{Entity, World};

pub const MAX_CAPTURED_MESSAGES: usize = 64;
pub const MAX_SPAWNS_PER_SCRIPT: usize = 8;
pub const MAX_SCRIPT_REENTRANCY_DEPTH: usize = 8;

/// Returns the current thread-local Rust↔Rhai script reentrancy depth.
pub fn script_reentrancy_depth() -> usize {
    CURRENT_SCRIPT_CONTEXT.with(|c| c.borrow().len())
}

/// Returns an error if pushing another script context would exceed [`MAX_SCRIPT_REENTRANCY_DEPTH`].
pub fn check_reentrancy_depth() -> Result<(), String> {
    if script_reentrancy_depth() >= MAX_SCRIPT_REENTRANCY_DEPTH {
        Err(format!(
            "Maximum script recursion depth ({MAX_SCRIPT_REENTRANCY_DEPTH}) exceeded"
        ))
    } else {
        Ok(())
    }
}

struct ScriptFrame {
    ctx: ScriptExecContext,
    world: Option<World>,
    spawns: usize,
    messages_emitted: usize,
}

thread_local! {
    pub(crate) static CURRENT_SCRIPT_CONTEXT: std::cell::RefCell<Vec<ScriptFrame>> = const { std::cell::RefCell::new(Vec::new()) };
    pub(crate) static CURRENT_TEST_VARS: std::cell::RefCell<std::collections::HashMap<String, rhai::Dynamic>> = std::cell::RefCell::new(std::collections::HashMap::new());
    pub(crate) static CAPTURED_MESSAGES: std::cell::RefCell<Vec<(Option<Entity>, String)>> = const { std::cell::RefCell::new(Vec::new()) };
    pub(crate) static CAPTURE_MESSAGES_ENABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(cfg!(test)) };
}

pub fn set_message_capture_enabled(enabled: bool) {
    CAPTURE_MESSAGES_ENABLED.with(|flag| flag.set(enabled));
}

pub struct MessageCaptureGuard {
    previous: bool,
}

impl MessageCaptureGuard {
    pub fn enable() -> Self {
        let previous = CAPTURE_MESSAGES_ENABLED.with(|flag| {
            let prev = flag.get();
            flag.set(true);
            prev
        });
        Self { previous }
    }
}

impl Drop for MessageCaptureGuard {
    fn drop(&mut self) {
        let prev = self.previous;
        CAPTURE_MESSAGES_ENABLED.with(|flag| flag.set(prev));
        clear_captured_messages();
    }
}

pub fn try_consume_message_quota() -> bool {
    CURRENT_SCRIPT_CONTEXT.with(|c| {
        let mut stack = c.borrow_mut();
        if let Some(frame) = stack.last_mut() {
            if frame.messages_emitted >= MAX_CAPTURED_MESSAGES {
                return false;
            }
            frame.messages_emitted += 1;
        }
        true
    })
}

pub fn try_consume_spawn_quota() -> bool {
    CURRENT_SCRIPT_CONTEXT.with(|c| {
        let mut stack = c.borrow_mut();
        if let Some(frame) = stack.last_mut() {
            if frame.spawns >= MAX_SPAWNS_PER_SCRIPT {
                return false;
            }
            frame.spawns += 1;
        }
        true
    })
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
    if !CAPTURE_MESSAGES_ENABLED.with(|flag| flag.get()) {
        return;
    }
    CAPTURED_MESSAGES.with(|m| {
        let mut buf = m.borrow_mut();
        if buf.len() < MAX_CAPTURED_MESSAGES {
            buf.push((recipient, message.into()));
        }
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
}

pub struct ScriptContextGuard<'a> {
    target_world: &'a mut World,
}

impl Drop for ScriptContextGuard<'_> {
    fn drop(&mut self) {
        let (restored, is_empty) = CURRENT_SCRIPT_CONTEXT.with(|c| {
            let mut stack = c.borrow_mut();
            let frame = stack.pop();
            (frame.and_then(|f| f.world), stack.is_empty())
        });
        if let Some(world) = restored {
            *self.target_world = world;
        }
        if is_empty {
            clear_test_vars();
            clear_captured_messages();
        }
    }
}

pub fn current_script_context() -> Option<ScriptExecContext> {
    CURRENT_SCRIPT_CONTEXT.with(|c| c.borrow().last().map(|f| f.ctx))
}

pub fn update_current_script_context(f: impl FnOnce(&mut ScriptExecContext)) {
    CURRENT_SCRIPT_CONTEXT.with(|c| {
        if let Some(frame) = c.borrow_mut().last_mut() {
            f(&mut frame.ctx);
        }
    });
}

pub fn push_script_context<'a>(
    entity: Entity,
    actor: Option<Entity>,
    target: Option<Entity>,
    world: &'a mut World,
) -> ScriptContextGuard<'a> {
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
        })
        .or_else(|| {
            world
                .query_one::<&oxide_core::Room>(entity)
                .ok()
                .and_then(|mut q| q.get().map(|_| entity))
        });

    let owned_world = std::mem::replace(world, World::new());

    CURRENT_SCRIPT_CONTEXT.with(|c| {
        c.borrow_mut().push(ScriptFrame {
            ctx: ScriptExecContext {
                entity,
                actor,
                target,
                room,
            },
            world: Some(owned_world),
            spawns: 0,
            messages_emitted: 0,
        });
    });

    ScriptContextGuard {
        target_world: world,
    }
}

struct RestoreWorldGuard(Option<World>);

impl Drop for RestoreWorldGuard {
    fn drop(&mut self) {
        if let Some(world) = self.0.take() {
            CURRENT_SCRIPT_CONTEXT.with(|c| {
                if let Some(frame) = c.borrow_mut().last_mut()
                    && frame.world.is_none()
                {
                    frame.world = Some(world);
                }
            });
        }
    }
}

pub fn with_current_world<R>(f: impl FnOnce(&mut World) -> R) -> Option<R> {
    // Move the top frame's `World` out and release the RefCell borrow before
    // invoking `f`, so nested `push_script_context` calls can push/pop safely
    // while same-frame reentrancy sees `None` instead of aliasing.
    let world = CURRENT_SCRIPT_CONTEXT.with(|c| {
        c.borrow_mut()
            .last_mut()
            .and_then(|frame| frame.world.take())
    })?;
    let mut guard = RestoreWorldGuard(Some(world));
    let res = f(guard.0.as_mut()?);
    Some(res)
}
