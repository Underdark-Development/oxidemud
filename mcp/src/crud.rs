//! Generic helpers for the uniform `<category>/<id>.toml` template CRUD.
//!
//! When an online WS connection is configured (`--ws`/`--key`) the create and
//! delete operations run through the server's `content.write` / `content.delete`
//! RPC methods so the MUD server's content tree is the source of truth. When
//! offline they write/delete directly on the local `content_path`, unchanged.

use std::collections::HashMap;
use std::fs;

use oxide_core::templates::TemplateRegistry;

use crate::content;
use crate::context::HandlerContext;

/// Create a template file under `<content_path>/<category>/<id>.toml`.
/// Refuses to overwrite if a template with `id` already exists.
pub async fn create<T: serde::Serialize>(
    ctx: &HandlerContext<'_>,
    id: &str,
    category: &str,
    noun: &str,
    template: T,
) -> String {
    if let Err(e) = ctx.validate_id(id) {
        return format!("Error: {e}");
    }
    let path = ctx.content_path().join(category).join(format!("{id}.toml"));
    if let Err(e) = ctx.validate_and_contain(id, &path) {
        return format!("Error: {e}");
    }
    let rel_path = format!("{category}/{id}.toml");
    if ctx.has_creds() {
        match ctx.list_online_files(Some(category)).await {
            Ok(files) => {
                if files.iter().any(|f| f == &rel_path) {
                    return format!(
                        "Error: {noun} '{id}' already exists; use update_template to modify it"
                    );
                }
            }
            Err(e) => return format!("Error: {e}"),
        }
    } else {
        let (_registry, file_map) = match ctx.load().await {
            Ok(v) => v,
            Err(e) => return format!("Error: {e}"),
        };
        if path.exists() || content::find_file(&file_map, category, id).is_ok() {
            return format!(
                "Error: {noun} '{id}' already exists; use update_template to modify it"
            );
        }
    }
    match toml::to_string_pretty(&template) {
        Ok(raw) => {
            let content = content::stamp_format_version(&raw);
            if ctx.has_creds() {
                online_write(ctx, category, id, &content, noun).await
            } else {
                match path.parent() {
                    Some(parent) => {
                        match fs::create_dir_all(parent).and_then(|_| fs::write(&path, &content)) {
                            Ok(()) => format!("Created {noun} '{id}'"),
                            Err(e) => format!("Error: failed to write {noun}: {e}"),
                        }
                    }
                    None => format!("Error: failed to write {noun}: invalid template path"),
                }
            }
        }
        Err(e) => format!("Error: failed to serialize {noun}: {e}"),
    }
}

/// Delete a template file and return a status string.
pub async fn delete(
    ctx: &HandlerContext<'_>,
    id: &str,
    confirm: bool,
    category: &str,
    noun: &str,
) -> String {
    if !confirm {
        return "Error: This is a destructive operation. Set `confirm` to true to proceed."
            .to_string();
    }
    if let Err(e) = ctx.validate_id(id) {
        return format!("Error: {e}");
    }
    if ctx.has_creds() {
        online_delete(ctx, category, id, noun).await
    } else {
        let (_registry, file_map) = match ctx.load().await {
            Ok(v) => v,
            Err(e) => return format!("Error: {e}"),
        };
        match content::delete_file(&file_map, category, id) {
            Ok(()) => format!("Deleted {noun} '{id}'"),
            Err(e) => format!("Error: {e}"),
        }
    }
}

/// Send a `content.write` RPC, reusing the exact offline success/error strings.
async fn online_write(
    ctx: &HandlerContext<'_>,
    category: &str,
    id: &str,
    content: &str,
    noun: &str,
) -> String {
    let rel_path = format!("{category}/{id}.toml");
    match ctx.write_online_file(&rel_path, content).await {
        Ok(()) => format!("Created {noun} '{id}'"),
        Err(e) => format!("Error: {e}"),
    }
}

/// Send a `content.delete` RPC, reusing the exact offline success/error strings.
async fn online_delete(ctx: &HandlerContext<'_>, category: &str, id: &str, noun: &str) -> String {
    let rel_path = format!("{category}/{id}.toml");
    match ctx.delete_online_file(&rel_path).await {
        Ok(()) => format!("Deleted {noun} '{id}'"),
        Err(e) => format!("Error: {e}"),
    }
}

/// List templates as a sorted `label:` block, matching `entity_list` formatting
/// ("No <label> found." when empty; "label:\n  id: name" trimmed).
pub async fn list(
    ctx: &HandlerContext<'_>,
    label: &str,
    collect: impl FnOnce(&TemplateRegistry) -> HashMap<String, String>,
) -> String {
    let (registry, _) = match ctx.load().await {
        Ok(v) => v,
        Err(e) => return format!("Error: {e}"),
    };
    let items = collect(&registry);
    crate::context::entity_list(&items, label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::Arc;

    #[derive(serde::Serialize)]
    struct DummyTemplate {
        id: String,
        name: String,
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "oxide_mcp_crud_test_{tag}_{}_{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[tokio::test]
    async fn create_stamps_format_version_and_refuses_overwrite() {
        let dir = temp_dir("no_overwrite");
        let pool = Arc::new(tokio::sync::Mutex::new(None));
        let url = None;
        let key = None;
        let ctx = HandlerContext::new(&dir, &url, &key, &pool);

        let res1 = create(
            &ctx,
            "goblin",
            "mobs",
            "mob",
            DummyTemplate {
                id: "goblin".to_string(),
                name: "Goblin".to_string(),
            },
        )
        .await;
        assert_eq!(res1, "Created mob 'goblin'");

        let path = dir.join("mobs").join("goblin.toml");
        let written = fs::read_to_string(&path).unwrap();
        assert!(written.starts_with("format_version = 1"));
        assert!(written.contains("name = \"Goblin\""));

        let res2 = create(
            &ctx,
            "goblin",
            "mobs",
            "mob",
            DummyTemplate {
                id: "goblin".to_string(),
                name: "Overwritten".to_string(),
            },
        )
        .await;
        assert!(res2.starts_with("Error:"));
        assert!(res2.contains("already exists"));

        let after = fs::read_to_string(&path).unwrap();
        assert_eq!(after, written);

        let _ = fs::remove_dir_all(&dir);
    }
}
