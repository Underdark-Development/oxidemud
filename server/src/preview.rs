use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use oxide_core::templates::TemplateRegistry;
use oxide_core::{
    AccessLevel, Alignment, Appearance, Attributes, Class, CombatStats, Description, Entity,
    Equipment, Experience, Gender, Health, Immortal, Inventory, LastActivity, Level, Mana, Name,
    Player, PlayerState, Position, PracticePoints, Race, RecallRoom, RoomKey, Stamina, VoidRoom,
    Wallet, World, ensure_void_room, is_void_room,
};

use crate::api::staging;
use crate::cmd::CommandDispatch;
use crate::connection::Connection;
use crate::prompt::send_preview_prompt;
use crate::registry::ConnectionRegistry;

pub type PreviewWorldBuilder = Box<dyn Fn(&TemplateRegistry) -> World + Send + Sync>;

static PREVIEW_BUILDER: OnceLock<PreviewWorldBuilder> = OnceLock::new();
static PREVIEW: OnceLock<Mutex<Option<PreviewWorld>>> = OnceLock::new();
/// Stored separately from `PREVIEW` so builder commands invoked inside
/// `execute_preview_command` never self-deadlock on `preview_lock()`.
static PREVIEW_TEMPLATES: OnceLock<RwLock<Option<TemplateRegistry>>> = OnceLock::new();
static PREVIEW_REVISION: AtomicU64 = AtomicU64::new(0);
static PREVIEW_INITIALIZED: AtomicBool = AtomicBool::new(false);

fn preview_templates_lock() -> &'static RwLock<Option<TemplateRegistry>> {
    PREVIEW_TEMPLATES.get_or_init(|| RwLock::new(None))
}

pub struct PreviewSession {
    pub live_entity: Entity,
    pub preview_entity: Entity,
    pub return_room_key: Option<String>,
    pub player_name: String,
}

pub struct PreviewWorld {
    pub world: World,
    pub registry: ConnectionRegistry,
    pub templates: TemplateRegistry,
    pub revision: u64,
    pub sessions: HashMap<String, PreviewSession>,
}

#[derive(Clone)]
struct PreviewAvatarSpec {
    name: Name,
    player: Player,
    access_level: AccessLevel,
    immortal: bool,
    race: Option<Race>,
    class: Option<Class>,
    gender: Option<Gender>,
    attrs: Option<Attributes>,
    health: Option<Health>,
    mana: Option<Mana>,
    stamina: Option<Stamina>,
    level: Option<Level>,
    xp: Option<Experience>,
    wallet: Option<Wallet>,
    player_state: Option<PlayerState>,
    appearance: Option<Appearance>,
    alignment: Option<Alignment>,
    description: Option<Description>,
}

fn preview_lock() -> &'static Mutex<Option<PreviewWorld>> {
    PREVIEW.get_or_init(|| Mutex::new(None))
}

/// Registers the world-builder hook used to populate a fresh [`PreviewWorld`]
/// from a merged [`TemplateRegistry`].
pub fn set_preview_world_builder(
    builder: impl Fn(&TemplateRegistry) -> World + Send + Sync + 'static,
) {
    let _ = PREVIEW_BUILDER.set(Box::new(builder));
}

fn build_world_from_registry(reg: &TemplateRegistry) -> World {
    if let Some(builder) = PREVIEW_BUILDER.get() {
        return builder(reg);
    }
    let mut world = World::new();
    let _ = ensure_void_room(&mut world);
    let _ = crate::reconcile_hot_safe_world(&mut world, reg);
    world
}

fn snapshot_avatar(world: &World, entity: Entity) -> PreviewAvatarSpec {
    let name = world
        .query_one::<&Name>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_else(|| Name::new("Builder"));
    let player = world
        .query_one::<&Player>(entity)
        .ok()
        .and_then(|mut q| q.get().cloned())
        .unwrap_or_else(|| Player::new(0));
    let access_level = world
        .query_one::<&AccessLevel>(oxide_core::resolve_original_entity(world, entity))
        .ok()
        .and_then(|mut q| q.get().copied())
        .unwrap_or(AccessLevel::Builder);
    let immortal = world.has::<Immortal>(entity);

    PreviewAvatarSpec {
        name,
        player,
        access_level,
        immortal,
        race: world
            .query_one::<&Race>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
        class: world
            .query_one::<&Class>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
        gender: world
            .query_one::<&Gender>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
        attrs: world
            .query_one::<&Attributes>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
        health: world
            .query_one::<&Health>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
        mana: world
            .query_one::<&Mana>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
        stamina: world
            .query_one::<&Stamina>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
        level: world
            .query_one::<&Level>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
        xp: world
            .query_one::<&Experience>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
        wallet: world
            .query_one::<&Wallet>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
        player_state: world
            .query_one::<&PlayerState>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
        appearance: world
            .query_one::<&Appearance>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
        alignment: world
            .query_one::<&Alignment>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
        description: world
            .query_one::<&Description>(entity)
            .ok()
            .and_then(|mut q| q.get().cloned()),
    }
}

fn find_void_room(world: &mut World) -> Entity {
    if let Some((e, _)) = world.query::<(Entity, &VoidRoom)>().iter().next() {
        return e;
    }
    ensure_void_room(world)
}

fn resolve_preview_room(
    world: &mut World,
    templates: &TemplateRegistry,
    preferred_key: Option<&str>,
) -> Entity {
    if let Some(key) = preferred_key
        && let Some(room) = templates.find_room_by_key(world, key)
    {
        return room;
    }
    for (area_id, area) in &templates.areas {
        if let Some(spawn) = area.spawns.first() {
            let spawn_key = format!("{area_id}:{}", spawn.room);
            if let Some(room) = templates.find_room_by_key(world, &spawn_key) {
                return room;
            }
        }
    }
    for (area_id, area) in &templates.areas {
        if let Some(room_id) = area.rooms.keys().next() {
            let key = format!("{area_id}:{room_id}");
            if let Some(room) = templates.find_room_by_key(world, &key) {
                return room;
            }
        }
    }
    find_void_room(world)
}

fn spawn_preview_avatar(world: &mut World, room: Entity, spec: &PreviewAvatarSpec) -> Entity {
    // Intentionally omit `DbId` so preview avatars never touch SQLite persistence.
    let entity = world.spawn((
        Position::new(room),
        spec.name.clone(),
        spec.player.clone(),
        spec.access_level,
        RecallRoom(room),
        Inventory::default(),
        Equipment::default(),
        PracticePoints(0),
        CombatStats::default(),
        LastActivity(std::time::Instant::now()),
    ));
    if spec.immortal {
        let _ = world.insert(entity, (Immortal,));
    }
    if let Some(v) = &spec.race {
        let _ = world.insert(entity, (v.clone(),));
    }
    if let Some(v) = &spec.class {
        let _ = world.insert(entity, (v.clone(),));
    }
    if let Some(v) = &spec.gender {
        let _ = world.insert(entity, (v.clone(),));
    }
    if let Some(v) = &spec.attrs {
        let _ = world.insert(entity, (v.clone(),));
    }
    if let Some(v) = &spec.health {
        let _ = world.insert(entity, (v.clone(),));
    }
    if let Some(v) = &spec.mana {
        let _ = world.insert(entity, (*v,));
    }
    if let Some(v) = &spec.stamina {
        let _ = world.insert(entity, (*v,));
    }
    if let Some(v) = &spec.level {
        let _ = world.insert(entity, (*v,));
    }
    if let Some(v) = &spec.xp {
        let _ = world.insert(entity, (*v,));
    }
    if let Some(v) = &spec.wallet {
        let _ = world.insert(entity, (v.clone(),));
    }
    if let Some(v) = &spec.player_state {
        let _ = world.insert(entity, (v.clone(),));
    }
    if let Some(v) = &spec.appearance {
        let _ = world.insert(entity, (v.clone(),));
    }
    if let Some(v) = &spec.alignment {
        let _ = world.insert(entity, (v.clone(),));
    }
    if let Some(v) = &spec.description {
        let _ = world.insert(entity, (v.clone(),));
    }
    entity
}

fn entity_room_key(world: &World, entity: Entity) -> Option<String> {
    let room = world
        .query_one::<&Position>(entity)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room))?;
    if is_void_room(world, room) {
        return None;
    }
    world
        .query_one::<&RoomKey>(room)
        .ok()
        .and_then(|mut q| q.get().map(|rk| rk.0.clone()))
}

fn rebuild_preview_preserving_sessions(
    slot: &mut Option<PreviewWorld>,
    templates: TemplateRegistry,
    revision: u64,
) {
    struct CarrySession {
        conn_id: String,
        live_entity: Entity,
        return_room_key: Option<String>,
        player_name: String,
        preferred_preview_room: Option<String>,
        spec: PreviewAvatarSpec,
        sender: Option<crate::ClientSender>,
        protocol: &'static str,
    }

    let mut carried = Vec::new();
    if let Some(old) = slot.take() {
        for (conn_id, sess) in old.sessions {
            let preferred_preview_room = entity_room_key(&old.world, sess.preview_entity)
                .or_else(|| sess.return_room_key.clone());
            let spec = snapshot_avatar(&old.world, sess.preview_entity);
            let sender = old.registry.sender(sess.preview_entity).cloned();
            let protocol = old.registry.protocol(sess.preview_entity);
            carried.push(CarrySession {
                conn_id,
                live_entity: sess.live_entity,
                return_room_key: sess.return_room_key,
                player_name: sess.player_name,
                preferred_preview_room,
                spec,
                sender,
                protocol,
            });
        }
    }

    let mut world = build_world_from_registry(&templates);
    let mut registry = ConnectionRegistry::new();
    let mut sessions = HashMap::new();

    for c in carried {
        let room =
            resolve_preview_room(&mut world, &templates, c.preferred_preview_room.as_deref());
        let preview_entity = spawn_preview_avatar(&mut world, room, &c.spec);
        if let Some(tx) = c.sender {
            registry.register(preview_entity, tx);
            registry.set_protocol(preview_entity, c.protocol);
        }
        sessions.insert(
            c.conn_id,
            PreviewSession {
                live_entity: c.live_entity,
                preview_entity,
                return_room_key: c.return_room_key,
                player_name: c.player_name,
            },
        );
    }

    let templates_copy = templates.clone();
    *slot = Some(PreviewWorld {
        world,
        registry,
        templates,
        revision,
        sessions,
    });
    if let Ok(mut t_guard) = preview_templates_lock().write() {
        *t_guard = Some(templates_copy);
    }
    PREVIEW_REVISION.store(revision, Ordering::SeqCst);
    PREVIEW_INITIALIZED.store(true, Ordering::SeqCst);
}

/// Returns the active [`TemplateRegistry`] for this connection — the isolated
/// preview registry when in preview mode, or the global committed live registry.
/// Safe to call while `execute_preview_command` holds `PREVIEW`.
pub fn active_templates(conn: &dyn Connection) -> Option<Arc<TemplateRegistry>> {
    if conn.is_in_preview() {
        let guard = preview_templates_lock()
            .read()
            .unwrap_or_else(|e| e.into_inner());
        return guard.as_ref().map(|t| Arc::new(t.clone()));
    }
    crate::get_templates()
}

/// Mutates the active [`TemplateRegistry`] for this connection — the isolated
/// preview registry when in preview mode, or live `TEMPLATES` otherwise.
/// Safe to call while `execute_preview_command` holds `PREVIEW`.
pub fn update_active_templates<F, R>(conn: &dyn Connection, f: F) -> Option<R>
where
    F: FnOnce(&mut TemplateRegistry) -> R,
{
    if conn.is_in_preview() {
        let mut guard = preview_templates_lock()
            .write()
            .unwrap_or_else(|e| e.into_inner());
        return guard.as_mut().map(f);
    }
    crate::update_templates(f).ok()
}

/// Returns the currently loaded preview revision if a [`PreviewWorld`] is initialized.
/// Lock-free so it is safe to call from inside preview command handlers.
pub fn preview_revision() -> Option<u64> {
    if PREVIEW_INITIALIZED.load(Ordering::SeqCst) {
        Some(PREVIEW_REVISION.load(Ordering::SeqCst))
    } else {
        None
    }
}

/// Commit a saved [`crate::EditorTarget`] inside the isolated [`PreviewWorld`]
/// without re-acquiring `preview_lock()`.
pub fn commit_editor_in_preview(
    conn: &dyn Connection,
    target: crate::EditorTarget,
    text: String,
) -> Result<String, String> {
    let mut guard = preview_lock().lock().unwrap_or_else(|e| e.into_inner());
    let Some(preview) = guard.as_mut() else {
        return Err("Preview world is not initialized.".to_string());
    };
    let mut tpl_guard = preview_templates_lock()
        .write()
        .unwrap_or_else(|e| e.into_inner());
    let res = crate::editor::apply_editor_target(
        &mut preview.world,
        tpl_guard.as_mut(),
        conn,
        target,
        text,
    );
    if res.is_ok()
        && let Some(ref updated) = *tpl_guard
    {
        preview.templates = updated.clone();
    }
    res
}

/// Runs a player command inside the isolated [`PreviewWorld`], keeping the
/// connection's preview entity synchronized if another builder reloaded preview.
pub fn execute_preview_command(
    commands: &CommandDispatch,
    conn: &mut dyn Connection,
    input: &str,
) -> Result<(), String> {
    let mut guard = preview_lock().lock().unwrap_or_else(|e| e.into_inner());
    let Some(preview) = guard.as_mut() else {
        return Err("Preview world is not initialized.".to_string());
    };
    if let Some(sess) = preview.sessions.get(conn.id())
        && conn.entity() != Some(sess.preview_entity)
    {
        conn.set_entity(sess.preview_entity);
    }
    commands.execute(&mut preview.world, conn, input, &preview.registry);
    // Sync any mutations made via `update_active_templates` back to preview.templates.
    if let Ok(tpl_guard) = preview_templates_lock().read()
        && let Some(ref updated) = *tpl_guard
    {
        preview.templates = updated.clone();
    }
    if conn.is_in_preview()
        && !conn.is_disconnected()
        && !conn.has_pending_preview_action()
        && let Some(ent) = conn.entity()
    {
        send_preview_prompt(&preview.world, ent, &preview.registry);
    }
    Ok(())
}

/// Pre-loads the merged `committed + .staging/` registry into [`PreviewWorld`]
/// without holding `WORLD` or `REGISTRY` locks (safe to run in `spawn_blocking`).
pub fn ensure_preview_loaded_sync(content_dir: &FsPath) -> Result<bool, String> {
    let rev_now = staging::current_revision_public();
    let needs_load = !PREVIEW_INITIALIZED.load(Ordering::SeqCst)
        || PREVIEW_REVISION.load(Ordering::SeqCst) != rev_now;
    if needs_load {
        let (templates, rev) = staging::load_merged_registry_sync(content_dir)?;
        let mut guard = preview_lock().lock().unwrap_or_else(|e| e.into_inner());
        rebuild_preview_preserving_sessions(&mut guard, templates, rev);
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Transitions a connected builder from the live world into the isolated [`PreviewWorld`].
pub fn enter_preview(
    live_world: &mut World,
    live_registry: &mut ConnectionRegistry,
    conn: &mut dyn Connection,
    content_dir: &FsPath,
) -> Result<String, String> {
    if conn.is_in_preview() {
        return Err("You are already in the Builder Preview realm.".to_string());
    }
    let live_entity = conn
        .entity()
        .ok_or_else(|| "No active player entity to enter preview with.".to_string())?;
    if live_world
        .query_one::<&oxide_core::Switched>(live_entity)
        .is_ok_and(|mut q| q.get().is_some())
    {
        return Err(
            "Return to your original body before entering Builder Preview mode.".to_string(),
        );
    }

    let spec = snapshot_avatar(live_world, live_entity);
    let player_name = spec.name.0.clone();
    let live_room = live_world
        .query_one::<&Position>(live_entity)
        .ok()
        .and_then(|mut q| q.get().map(|p| p.room));
    let return_room_key = entity_room_key(live_world, live_entity);

    let rev_now = staging::current_revision_public();
    let needs_load = {
        let guard = preview_lock().lock().unwrap_or_else(|e| e.into_inner());
        match guard.as_ref() {
            Some(p) => p.revision != rev_now,
            None => true,
        }
    };

    if needs_load {
        let (templates, rev) = staging::load_merged_registry_sync(content_dir)?;
        let mut guard = preview_lock().lock().unwrap_or_else(|e| e.into_inner());
        rebuild_preview_preserving_sessions(&mut guard, templates, rev);
    }

    let (revision, preview_entity) = {
        let mut guard = preview_lock().lock().unwrap_or_else(|e| e.into_inner());
        let preview = guard
            .as_mut()
            .ok_or_else(|| "Failed to initialize PreviewWorld.".to_string())?;
        let room = resolve_preview_room(
            &mut preview.world,
            &preview.templates,
            return_room_key.as_deref(),
        );
        let preview_entity = spawn_preview_avatar(&mut preview.world, room, &spec);
        if let Some(tx) = conn.output_sender() {
            preview.registry.register(preview_entity, tx);
            preview
                .registry
                .set_protocol(preview_entity, conn.protocol_name());
        }
        preview.sessions.insert(
            conn.id().to_string(),
            PreviewSession {
                live_entity,
                preview_entity,
                return_room_key: return_room_key.clone(),
                player_name: player_name.clone(),
            },
        );
        (preview.revision, preview_entity)
    };

    // Park live entity in Void and remove from live ConnectionRegistry so live players
    // do not interact with the builder while previewing.
    let void_room = find_void_room(live_world);
    if let Ok(mut q) = live_world.query_one::<&mut Position>(live_entity)
        && let Some(pos) = q.get()
    {
        pos.room = void_room;
    }
    if let Some(old_room) = live_room
        && old_room != void_room
    {
        live_registry.broadcast_to_room_perceived(
            live_world,
            old_room,
            live_entity,
            false,
            &format!("{player_name} steps into the Builder Preview realm.\r\n"),
            None,
        );
    }
    live_registry.unregister(live_entity);

    conn.set_entity(preview_entity);
    conn.set_in_preview(true);

    let dirty = staging::staging_status_public(content_dir)["dirty"]
        .as_bool()
        .unwrap_or(false);
    let dirty_note = if dirty {
        "uncommitted staged changes active"
    } else {
        "clean (matches committed content)"
    };
    Ok(format!(
        "Entered Builder Preview World (rev {revision}, {dirty_note}). Use '@preview reload' after MCP edits or '@preview exit' to return."
    ))
}

/// Restores a builder from the isolated [`PreviewWorld`] back to their live entity.
pub fn exit_preview(
    live_world: &mut World,
    live_registry: &mut ConnectionRegistry,
    conn: &mut dyn Connection,
    announce: bool,
) -> Result<String, String> {
    let session = {
        let mut guard = preview_lock().lock().unwrap_or_else(|e| e.into_inner());
        let Some(preview) = guard.as_mut() else {
            conn.set_in_preview(false);
            return Err("Preview world is not active.".to_string());
        };
        let Some(sess) = preview.sessions.remove(conn.id()) else {
            conn.set_in_preview(false);
            return Err("No active preview session for your connection.".to_string());
        };
        preview.registry.unregister(sess.preview_entity);
        let _ = preview.world.despawn(sess.preview_entity);
        sess
    };

    conn.set_entity(session.live_entity);
    conn.set_in_preview(false);

    let dest_room = session
        .return_room_key
        .as_deref()
        .and_then(|key| {
            let mut q = live_world.query::<(Entity, &RoomKey)>();
            q.iter().find(|(_, rk)| rk.0 == key).map(|(ent, _)| ent)
        })
        .unwrap_or_else(|| find_void_room(live_world));

    if let Ok(mut q) = live_world.query_one::<&mut Position>(session.live_entity)
        && let Some(pos) = q.get()
    {
        pos.room = dest_room;
    }

    if announce {
        if let Some(tx) = conn.output_sender() {
            live_registry.register(session.live_entity, tx);
            live_registry.set_protocol(session.live_entity, conn.protocol_name());
        }
        live_registry.broadcast_to_room_perceived(
            live_world,
            dest_room,
            session.live_entity,
            false,
            &format!(
                "{} returns from the Builder Preview realm.\r\n",
                session.player_name
            ),
            None,
        );
    }

    Ok("Exited Builder Preview World and returned to the live world.".to_string())
}

/// Reloads [`PreviewWorld`] from the merged `committed + .staging/` tree while
/// keeping all connected builders in preview at their current room key if present.
pub fn reload_preview(conn: &mut dyn Connection, content_dir: &FsPath) -> Result<String, String> {
    if !conn.is_in_preview() {
        return Err("You must be in preview mode to reload it ('@preview enter').".to_string());
    }

    let (templates, rev) = staging::load_merged_registry_sync(content_dir)?;
    let new_entity = {
        let mut guard = preview_lock().lock().unwrap_or_else(|e| e.into_inner());
        rebuild_preview_preserving_sessions(&mut guard, templates, rev);
        guard
            .as_ref()
            .and_then(|p| p.sessions.get(conn.id()).map(|s| s.preview_entity))
    };
    if let Some(ent) = new_entity {
        conn.set_entity(ent);
    }

    Ok(format!(
        "Reloaded Builder Preview World from committed + .staging (rev {rev})."
    ))
}

#[cfg(test)]
pub fn reset_preview_for_test() {
    let mut guard = preview_lock().lock().unwrap_or_else(|e| e.into_inner());
    *guard = None;
    if let Ok(mut t_guard) = preview_templates_lock().write() {
        *t_guard = None;
    }
    PREVIEW_REVISION.store(0, Ordering::SeqCst);
    PREVIEW_INITIALIZED.store(false, Ordering::SeqCst);
}

#[cfg(test)]
pub fn with_preview_world_for_test<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut PreviewWorld) -> R,
{
    let mut guard = preview_lock().lock().unwrap_or_else(|e| e.into_inner());
    guard.as_mut().map(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::WsConnection;
    use oxide_core::{Room, RoomFlags};
    use std::path::PathBuf;

    static PREVIEW_TEST_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

    fn lock_preview_test() -> std::sync::MutexGuard<'static, ()> {
        PREVIEW_TEST_LOCK
            .get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn seed_content_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "oxide_preview_test_{tag}_{}_{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        std::fs::create_dir_all(dir.join("areas/vale/rooms")).unwrap();
        std::fs::write(
            dir.join("areas/vale/area.toml"),
            "id = \"vale\"\nname = \"Vale\"\ndescription = \"\"\n[[spawns]]\nroom = \"square\"\nlabel = \"Square\"\ndescription = \"Spawn\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("areas/vale/rooms/square.toml"),
            "id = \"square\"\narea = \"vale\"\nname = \"Town Square\"\ndescription = \"Committed desc\"\n",
        )
        .unwrap();
        dir
    }

    fn setup_live_world() -> (World, ConnectionRegistry, Entity, Entity, Entity) {
        let mut live_world = World::new();
        let void_room = ensure_void_room(&mut live_world);
        let square = live_world.spawn((
            Room::new("Town Square", "Committed desc"),
            RoomFlags(0),
            RoomKey("vale:square".into()),
            Position::new(void_room),
        ));
        if let Ok(mut q) = live_world.query_one::<&mut Position>(square)
            && let Some(p) = q.get()
        {
            p.room = square;
        }
        let player = live_world.spawn((
            Position::new(square),
            Name::new("BuilderBob"),
            Player::new(1),
            AccessLevel::Builder,
        ));
        let live_registry = ConnectionRegistry::new();
        (live_world, live_registry, void_room, square, player)
    }

    #[test]
    fn preview_enter_reload_and_exit_isolate_live_world() {
        let _test_guard = lock_preview_test();
        reset_preview_for_test();
        let dir = seed_content_dir("enter_reload_exit");

        // Stage an uncommitted new room before entering preview.
        staging::stage_write_public(
            &dir,
            "areas/vale/rooms/secret.toml",
            "id = \"secret\"\narea = \"vale\"\nname = \"Secret Loft\"\ndescription = \"Staged room\"\n",
        )
        .unwrap();

        let (mut live_world, mut live_registry, void_room, square, live_player) =
            setup_live_world();
        let (mut conn, _rx) = WsConnection::new("preview-conn-1".into());
        conn.set_access_level(AccessLevel::Builder);
        conn.set_entity(live_player);
        live_registry.register(live_player, conn.output_sender().unwrap());

        // Live world does not have the staged room.
        assert!(
            !live_world
                .query::<&RoomKey>()
                .iter()
                .any(|rk| rk.0 == "vale:secret")
        );

        let msg = enter_preview(&mut live_world, &mut live_registry, &mut conn, &dir).unwrap();
        assert!(msg.contains("Entered Builder Preview World"));
        assert!(conn.is_in_preview());
        assert!(!live_registry.is_connected(live_player));

        // Live entity is parked in VoidRoom while builder previews.
        let parked_room = live_world
            .query_one::<&Position>(live_player)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(parked_room, void_room);

        // PreviewWorld sees both committed and staged rooms without affecting live world.
        let has_secret_in_preview = with_preview_world_for_test(|p| {
            p.templates
                .find_room_by_key(&p.world, "vale:secret")
                .is_some()
        })
        .unwrap();
        assert!(has_secret_in_preview);

        // Stage another edit externally (e.g. via MCP) and reload preview.
        staging::stage_write_public(
            &dir,
            "areas/vale/rooms/loft2.toml",
            "id = \"loft2\"\narea = \"vale\"\nname = \"Upper Loft\"\ndescription = \"Reloaded room\"\n",
        )
        .unwrap();
        let reload_msg = reload_preview(&mut conn, &dir).unwrap();
        assert!(reload_msg.contains("Reloaded Builder Preview World"));
        let has_loft2_in_preview = with_preview_world_for_test(|p| {
            p.templates
                .find_room_by_key(&p.world, "vale:loft2")
                .is_some()
        })
        .unwrap();
        assert!(has_loft2_in_preview);

        // Exit preview restores live entity to original room and re-registers connection.
        let preview_ent = conn.entity().unwrap();
        let exit_msg = exit_preview(&mut live_world, &mut live_registry, &mut conn, true).unwrap();
        assert!(exit_msg.contains("Exited Builder Preview World"));
        assert!(!conn.is_in_preview());
        assert_eq!(conn.entity(), Some(live_player));
        assert!(live_registry.is_connected(live_player));

        let returned_room = live_world
            .query_one::<&Position>(live_player)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(returned_room, square);

        // Preview avatar entity was despawned from PreviewWorld.
        let still_exists = with_preview_world_for_test(|p| p.world.contains(preview_ent)).unwrap();
        assert!(!still_exists);

        reset_preview_for_test();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn preview_disconnect_restores_live_entity_to_return_room() {
        let _test_guard = lock_preview_test();
        reset_preview_for_test();
        let dir = seed_content_dir("disconnect");

        let (mut live_world, mut live_registry, void_room, square, live_player) =
            setup_live_world();
        let (mut conn, _rx) = WsConnection::new("preview-conn-dc".into());
        conn.set_access_level(AccessLevel::Builder);
        conn.set_entity(live_player);
        live_registry.register(live_player, conn.output_sender().unwrap());

        enter_preview(&mut live_world, &mut live_registry, &mut conn, &dir).unwrap();
        let parked_room = live_world
            .query_one::<&Position>(live_player)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(parked_room, void_room);

        // Disconnect exit (`announce = false`) restores entity & position without re-registering.
        exit_preview(&mut live_world, &mut live_registry, &mut conn, false).unwrap();
        assert!(!conn.is_in_preview());
        assert_eq!(conn.entity(), Some(live_player));
        assert!(!live_registry.is_connected(live_player));

        let restored_room = live_world
            .query_one::<&Position>(live_player)
            .unwrap()
            .get()
            .unwrap()
            .room;
        assert_eq!(restored_room, square);

        reset_preview_for_test();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
