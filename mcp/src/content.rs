pub use oxide_core::content::{
    area_dir_from_file, assert_within_content_dir, delete_file, find_file, validate_content_id,
    FileMap,
};

/// Stamp `format_version = CURRENT_FORMAT_VERSION` at the top of serialized
/// template TOML when not already present.
pub(crate) fn stamp_format_version(toml_str: &str) -> String {
    let ver = oxide_core::content_version::CURRENT_FORMAT_VERSION;
    if let Ok(mut doc) = toml_str.parse::<toml_edit::DocumentMut>() {
        if !doc.contains_key("format_version") {
            let mut out = format!("format_version = {ver}\n\n");
            out.push_str(&doc.to_string());
            return out;
        }
        doc["format_version"] = toml_edit::value(ver as i64);
        return doc.to_string();
    }
    format!("format_version = {ver}\n\n{toml_str}")
}
