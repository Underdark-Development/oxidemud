use crate::bindings;
use crate::TestResult;
use rhai::{Engine, AST};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::RwLock;

const MAX_SCRIPT_FILE_BYTES: u64 = 256 * 1024;

pub struct ScriptEngine {
    pub(crate) engine: Engine,
    pub(crate) script_dir: PathBuf,
    pub(crate) ast_cache: RwLock<HashMap<String, AST>>,
}

impl ScriptEngine {
    pub fn new(script_dir: impl Into<PathBuf>) -> Self {
        let mut engine = Engine::new();
        bindings::register_runtime(&mut engine);

        ScriptEngine {
            engine,
            script_dir: script_dir.into(),
            ast_cache: RwLock::new(HashMap::new()),
        }
    }

    /// Resolve a relative script path safely within `self.script_dir`, rejecting traversal.
    pub(crate) fn resolve_script_path(&self, rel_path: &str) -> Result<PathBuf, String> {
        let rel = Path::new(rel_path);
        if rel_path.is_empty() || rel.is_absolute() {
            tracing::warn!(
                target: "security",
                path = %rel_path,
                "Blocked invalid or escaping script path"
            );
            return Err(format!("Invalid script path: {rel_path}"));
        }
        for comp in rel.components() {
            if matches!(
                comp,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            ) {
                tracing::warn!(
                    target: "security",
                    path = %rel_path,
                    "Blocked invalid or escaping script path"
                );
                return Err(format!(
                    "Path traversal not allowed in script path: {rel_path}"
                ));
            }
        }

        let joined = self.script_dir.join(rel);
        if joined.exists() && self.script_dir.exists() {
            let canon_dir = std::fs::canonicalize(&self.script_dir)
                .map_err(|e| format!("Failed to resolve script directory: {e}"))?;
            let canon_target = std::fs::canonicalize(&joined)
                .map_err(|e| format!("Failed to resolve script {rel_path}: {e}"))?;
            if !canon_target.starts_with(&canon_dir) {
                tracing::warn!(
                    target: "security",
                    path = %rel_path,
                    "Blocked invalid or escaping script path"
                );
                return Err(format!("Script path escapes script directory: {rel_path}"));
            }
        }
        Ok(joined)
    }

    /// Retrieve or compile an AST for the given script path relative to the script directory.
    pub fn get_ast(&self, rel_path: &str) -> Result<AST, String> {
        {
            let cache = self.ast_cache.read().unwrap_or_else(|e| e.into_inner());
            if let Some(ast) = cache.get(rel_path) {
                return Ok(ast.clone());
            }
        }

        let full_path = self.resolve_script_path(rel_path)?;
        let meta = std::fs::metadata(&full_path).map_err(|e| {
            let err = format!("Failed to stat script {}: {}", rel_path, e);
            tracing::warn!(script = %rel_path, error = %err, "Failed to load or compile script");
            err
        })?;
        if meta.len() > MAX_SCRIPT_FILE_BYTES {
            let err = format!(
                "Script {} exceeds max size of {} bytes",
                rel_path, MAX_SCRIPT_FILE_BYTES
            );
            tracing::warn!(script = %rel_path, error = %err, "Failed to load or compile script");
            return Err(err);
        }
        let content = std::fs::read_to_string(&full_path).map_err(|e| {
            let err = format!("Failed to read script {}: {}", rel_path, e);
            tracing::warn!(script = %rel_path, error = %err, "Failed to load or compile script");
            err
        })?;

        let processed = strip_tests(&content);
        let ast = self.engine.compile(&processed).map_err(|e| {
            let err = format!("Compile error in {}: {}", rel_path, e);
            tracing::warn!(script = %rel_path, error = %err, "Failed to load or compile script");
            err
        })?;

        let mut cache = self.ast_cache.write().unwrap_or_else(|e| e.into_inner());
        cache.insert(rel_path.to_string(), ast.clone());
        Ok(ast)
    }

    fn build_capturing_engine() -> (Engine, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        let mut engine = Engine::new();
        bindings::register_all(&mut engine);
        let output = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let out_print = std::sync::Arc::clone(&output);
        engine.on_print(move |s| {
            let mut buf = out_print.lock().unwrap_or_else(|e| e.into_inner());
            buf.push(s.to_string());
        });
        let out_debug = std::sync::Arc::clone(&output);
        engine.on_debug(move |s, source, pos| {
            let line = match source {
                Some(src) => format!("[DEBUG {src}:{pos}] {s}"),
                None => format!("[DEBUG {pos}] {s}"),
            };
            let mut buf = out_debug.lock().unwrap_or_else(|e| e.into_inner());
            buf.push(line);
        });
        (engine, output)
    }

    pub fn eval_capturing_output(
        &self,
        script: &str,
    ) -> (Result<Option<String>, String>, Vec<String>) {
        let _capture = crate::context::MessageCaptureGuard::enable();
        let (engine, output) = Self::build_capturing_engine();
        let processed = strip_tests(script);
        let result = match engine.eval::<rhai::Dynamic>(&processed) {
            Ok(val) if val.is_unit() => Ok(None),
            Ok(val) => Ok(Some(val.to_string())),
            Err(e) => Err(e.to_string()),
        };
        let captured = output.lock().unwrap_or_else(|e| e.into_inner()).clone();
        (result, captured)
    }

    pub fn run_tests_capturing_output(&self, script: &str) -> (Vec<TestResult>, Vec<String>) {
        let _capture = crate::context::MessageCaptureGuard::enable();
        let (engine, output) = Self::build_capturing_engine();
        let results = Self::run_tests_on_engine(&engine, script);
        let captured = output.lock().unwrap_or_else(|e| e.into_inner()).clone();
        (results, captured)
    }

    pub fn eval(&self, script: &str) -> Result<(), Box<dyn std::error::Error>> {
        let processed = strip_tests(script);
        self.engine.run(&processed)?;
        Ok(())
    }

    pub fn eval_with_options(
        &self,
        script: &str,
        include_tests: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let processed = if include_tests {
            script.to_string()
        } else {
            strip_tests(script)
        };
        self.engine.run(&processed)?;
        Ok(())
    }

    pub fn run_tests(&self, script: &str) -> Vec<TestResult> {
        let mut test_engine = Engine::new();
        bindings::register_all(&mut test_engine);
        Self::run_tests_on_engine(&test_engine, script)
    }

    fn run_tests_on_engine(engine: &Engine, script: &str) -> Vec<TestResult> {
        let _capture = crate::context::MessageCaptureGuard::enable();
        let mut results = Vec::new();
        let blocks = parse_test_blocks(script);

        if !blocks.is_empty() {
            for (idx, block) in blocks.iter().enumerate() {
                let test_script = construct_test_script(script, &blocks, idx);
                match engine.run(&test_script) {
                    Ok(_) => results.push(TestResult {
                        name: block.name.clone(),
                        success: true,
                        error: None,
                    }),
                    Err(e) => results.push(TestResult {
                        name: block.name.clone(),
                        success: false,
                        error: Some(e.to_string()),
                    }),
                }
            }
        } else {
            // Fallback: run test_* functions if any
            let test_fns = find_test_functions(script);
            if !test_fns.is_empty() {
                match engine.compile(script) {
                    Ok(ast) => {
                        for test_name in test_fns {
                            crate::context::clear_captured_messages();
                            let mut world = oxide_core::World::new();
                            let room = world.spawn((
                                oxide_core::Room::new("Test Room", "A test room."),
                                oxide_core::RoomKey("test:room".to_string()),
                                oxide_core::RoomExits(vec![oxide_core::Exit::new(
                                    oxide_core::Direction::North,
                                    hecs::Entity::DANGLING,
                                )]),
                            ));

                            let item = world.spawn((
                                oxide_core::Name("Test Dagger".to_string()),
                                oxide_core::Item::new("test:dagger"),
                                oxide_core::ActiveScriptEffects::default(),
                                oxide_core::ScriptParams::default(),
                            ));

                            let mut actor_inv = oxide_core::Inventory::new();
                            actor_inv.0.push(item);

                            let actor = world.spawn((
                                oxide_core::Name("Tester".to_string()),
                                oxide_core::Level(10),
                                oxide_core::Attributes::default(),
                                oxide_core::Health::new(100),
                                oxide_core::Mana::new(100),
                                oxide_core::Stamina::new(100),
                                oxide_core::LearnedSkills::new(),
                                actor_inv,
                                oxide_core::Equipment::default(),
                                oxide_core::ActiveScriptEffects::default(),
                                oxide_core::SkillCooldowns::default(),
                                oxide_core::Position::new(room),
                            ));

                            let target = world.spawn((
                                oxide_core::Name("Target".to_string()),
                                oxide_core::Level(10),
                                oxide_core::Attributes::default(),
                                oxide_core::Health::new(100),
                                oxide_core::Mana::new(100),
                                oxide_core::Stamina::new(100),
                                oxide_core::LearnedSkills::default(),
                                oxide_core::Inventory::default(),
                                oxide_core::Equipment::default(),
                                oxide_core::ActiveScriptEffects::default(),
                                oxide_core::SkillCooldowns::default(),
                                oxide_core::Position::new(room),
                            ));

                            let _guard = crate::context::push_script_context(
                                actor,
                                Some(actor),
                                Some(target),
                                &mut world,
                            );

                            let init_hit_ctx = oxide_core::HitContext {
                                attacker: actor,
                                target,
                                is_offhand: false,
                                is_aborted: false,
                                abort_reason: None,
                                hit_modifier: 0,
                                override_hit: None,
                            };

                            crate::context::set_test_var(
                                "__test_default_skill_rank",
                                rhai::Dynamic::from(100_i64),
                            );
                            crate::context::set_test_var("self", rhai::Dynamic::from(actor));
                            crate::context::set_test_var("actor", rhai::Dynamic::from(actor));
                            crate::context::set_test_var("target", rhai::Dynamic::from(target));
                            crate::context::set_test_var("room", rhai::Dynamic::from(room));
                            crate::context::set_test_var("item", rhai::Dynamic::from(item));
                            crate::context::set_test_var(
                                "message",
                                rhai::Dynamic::from("open sesame".to_string()),
                            );
                            crate::context::set_test_var(
                                "hit_ctx",
                                rhai::Dynamic::from(init_hit_ctx.clone()),
                            );

                            let mut scope = rhai::Scope::new();
                            scope.push("self", actor);
                            scope.push("actor", actor);
                            scope.push("target", target);
                            scope.push("room", room);
                            scope.push("item", item);
                            scope.push("message", "open sesame".to_string());
                            scope.push("hit_ctx", init_hit_ctx);

                            match engine.call_fn::<()>(&mut scope, &ast, &test_name, ()) {
                                Ok(_) => results.push(TestResult {
                                    name: test_name,
                                    success: true,
                                    error: None,
                                }),
                                Err(e) => results.push(TestResult {
                                    name: test_name,
                                    success: false,
                                    error: Some(e.to_string()),
                                }),
                            }
                        }
                    }
                    Err(e) => {
                        results.push(TestResult {
                            name: "Compilation".to_string(),
                            success: false,
                            error: Some(e.to_string()),
                        });
                    }
                }
            }
        }
        results
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn engine_mut(&mut self) -> &mut Engine {
        &mut self.engine
    }
}

impl Default for ScriptEngine {
    fn default() -> Self {
        Self::new("content/scripts")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestBlock {
    pub name: String,
    pub start_line: usize,
    pub end_line: usize,
}

pub fn parse_test_blocks(script: &str) -> Vec<TestBlock> {
    let mut blocks = Vec::new();
    let mut current_start = None;
    let mut current_name = None;

    for (line_idx, line) in script.lines().enumerate() {
        let trimmed = line.trim();
        if let Some(stripped) = trimmed.strip_prefix("//#test") {
            let name = stripped.trim().to_string();
            let name = if name.is_empty() {
                format!("Test at line {}", line_idx + 1)
            } else {
                name
            };
            current_start = Some(line_idx);
            current_name = Some(name);
        } else if trimmed == "//#end" {
            if let (Some(start), Some(name)) = (current_start.take(), current_name.take()) {
                blocks.push(TestBlock {
                    name,
                    start_line: start,
                    end_line: line_idx,
                });
            }
        }
    }
    blocks
}

pub fn construct_test_script(script: &str, blocks: &[TestBlock], target_idx: usize) -> String {
    let target = &blocks[target_idx];
    let mut output = Vec::new();

    for (line_idx, line) in script.lines().enumerate() {
        if line_idx >= target.start_line && line_idx <= target.end_line {
            if line_idx == target.start_line || line_idx == target.end_line {
                output.push("");
            } else {
                output.push(line);
            }
        } else {
            let in_other_block = blocks.iter().enumerate().any(|(idx, b)| {
                idx != target_idx && line_idx >= b.start_line && line_idx <= b.end_line
            });
            if in_other_block {
                output.push("");
            } else {
                output.push(line);
            }
        }
    }
    output.join("\n")
}

pub fn strip_tests(script: &str) -> String {
    let blocks = parse_test_blocks(script);
    let mut output = Vec::new();

    for (line_idx, line) in script.lines().enumerate() {
        let in_any_block = blocks
            .iter()
            .any(|b| line_idx >= b.start_line && line_idx <= b.end_line);
        if in_any_block {
            output.push("");
        } else {
            output.push(line);
        }
    }
    output.join("\n")
}

fn find_test_functions(script: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in script.lines() {
        let line = line.trim();
        if line.starts_with("fn ") {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                let name_part = parts[1];
                if let Some(idx) = name_part.find('(') {
                    let name = &name_part[..idx];
                    if name.starts_with("test_") {
                        names.push(name.to_string());
                    }
                }
            }
        }
    }
    names
}
