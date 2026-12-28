//! Safe path mapping for the preserved game's bundled assets.
//! Requests are resolved only inside the packaged asset roots; this module never fetches URLs.

use std::path::{Component, Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetRoot {
    Game,
    Template,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetRequest {
    pub root: AssetRoot,
    pub relative_path: PathBuf,
    pub content_type: &'static str,
}

impl AssetRequest {
    pub fn parse(raw_path: &str) -> Result<Self, String> {
        let without_query = raw_path.split(['?', '#']).next().unwrap_or_default();
        let decoded = percent_decode_path(without_query)?;
        let normalized = decoded.replace('\\', "/");
        let normalized = normalized.trim_start_matches('/');

        let (root, relative_path) = if let Some(path) = normalized.strip_prefix("static/socialwars/") {
            (AssetRoot::Game, PathBuf::from(path))
        } else if let Some(path) = normalized.strip_prefix("assets/") {
            (AssetRoot::Game, PathBuf::from(path))
        } else if let Some(path) = normalized.strip_prefix("img/") {
            (AssetRoot::Template, PathBuf::from("img").join(path))
        } else if let Some(path) = normalized.strip_prefix("avatars/") {
            (AssetRoot::Template, PathBuf::from("avatars").join(path))
        } else if let Some(path) = normalized.strip_prefix("css/") {
            (AssetRoot::Template, PathBuf::from("css").join(path))
        } else {
            return Err("Unknown asset route".to_owned());
        };

        if relative_path.as_os_str().is_empty()
            || relative_path.components().any(|component| {
                !matches!(component, Component::Normal(_))
            })
        {
            return Err("Invalid asset path".to_owned());
        }

        let extension = relative_path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let content_type = match extension.as_str() {
            "swf" => "application/x-shockwave-flash",
            "jpg" | "jpeg" => "image/jpeg",
            "png" => "image/png",
            "mp3" => "audio/mpeg",
            "flv" => "video/x-flv",
            "xml" => "application/xml",
            "json" => "application/json",
            "css" => "text/css; charset=utf-8",
            "html" => "text/html; charset=utf-8",
            _ => "application/octet-stream",
        };

        Ok(Self {
            root,
            relative_path,
            content_type,
        })
    }

    /// Resolve a request against a root and reject symlink/path traversal outside it.
    pub fn resolve_existing(&self, game_root: &Path, template_root: &Path) -> Result<PathBuf, String> {
        let root = match self.root {
            AssetRoot::Game => game_root,
            AssetRoot::Template => template_root,
        };
        let canonical_root = root
            .canonicalize()
            .map_err(|error| format!("Could not resolve asset root: {error}"))?;
        let candidate = canonical_root.join(&self.relative_path);
        let canonical_candidate = candidate
            .canonicalize()
            .map_err(|error| format!("Asset not found: {error}"))?;

        if !canonical_candidate.starts_with(&canonical_root) {
            return Err("Asset path escaped its packaged root".to_owned());
        }
        if !canonical_candidate.is_file() {
            return Err("Asset path is not a file".to_owned());
        }
        Ok(canonical_candidate)
    }
}

/// The SWF's runtime requests are relative to `/static/socialwars/`.
/// Keep the asset root name explicit so the Android packager can select files
/// without including historical Flash builds that the app will not use.
pub const REQUIRED_GAME_ASSET_PREFIXES: &[&str] = &[
    "flash/SWLoader.swf",
    "flash/Basesec_1.5.4.swf",
    "sprites/",
    "thumbs/",
    "images/",
    "sounds/",
    "fonts/",
    "characters_2/",
    "externalized/",
    "fx/",
    "magic/",
    "swf/",
];


/// Decode URL path escapes before validating components. This prevents encoded
/// dot-segments or encoded separators from bypassing the path allowlist.
fn percent_decode_path(value: &str) -> Result<String, String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err("Malformed percent-escape in asset path".to_owned());
            }
            let high = hex_value(bytes[index + 1])?;
            let low = hex_value(bytes[index + 2])?;
            decoded.push((high << 4) | low);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).map_err(|_| "Asset path is not valid UTF-8".to_owned())
}

fn hex_value(value: u8) -> Result<u8, String> {
    match value {
        b'0'..=b'9' => Ok(value - b'0'),
        b'a'..=b'f' => Ok(value - b'a' + 10),
        b'A'..=b'F' => Ok(value - b'A' + 10),
        _ => Err("Malformed percent-escape in asset path".to_owned()),
    }
}
