use acpc_core::private_fs::write_private_file;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use tempfile::TempDir;
use url::Url;

const MOST_SAVED_FILES: usize = 64;
const HASH_BYTES: usize = 8;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ToolImage {
    pub mime_type: String,
    pub width: Option<u64>,
    pub height: Option<u64>,
    pub path: PathBuf,
}

pub(crate) struct ReceivedImage {
    mime_type: String,
    extension: &'static str,
    width: Option<u64>,
    height: Option<u64>,
    uri: Option<String>,
    data: String,
}

#[derive(Clone, Default)]
pub(crate) struct ImageFiles {
    folder: Arc<OnceLock<Option<TempDir>>>,
}

impl ImageFiles {
    pub(crate) fn shown(&self, images: &[ReceivedImage]) -> Vec<ToolImage> {
        images
            .iter()
            .filter_map(|image| {
                Some(ToolImage {
                    mime_type: image.mime_type.clone(),
                    width: image.width,
                    height: image.height,
                    path: image.local_file().or_else(|| self.saved(image))?,
                })
            })
            .fold(Vec::new(), |mut kept, image| {
                if !kept.contains(&image) {
                    kept.push(image);
                }
                kept
            })
    }

    fn saved(&self, image: &ReceivedImage) -> Option<PathBuf> {
        let bytes = STANDARD.decode(image.data.trim()).ok()?;
        if bytes.is_empty() {
            return None;
        }
        let folder = self
            .folder
            .get_or_init(|| {
                tempfile::Builder::new()
                    .prefix("acpc-images-")
                    .tempdir()
                    .ok()
            })
            .as_ref()?
            .path();
        let hash = hex::encode(
            Sha256::digest(&bytes)
                .iter()
                .take(HASH_BYTES)
                .copied()
                .collect::<Vec<_>>(),
        );
        let path = folder.join(format!("{hash}.{}", image.extension));
        if path.is_file() {
            return Some(path);
        }
        let saved_files = std::fs::read_dir(folder).ok()?.count();
        (saved_files < MOST_SAVED_FILES && write_private_file(&path, &bytes).is_ok())
            .then_some(path)
    }
}

impl ReceivedImage {
    fn local_file(&self) -> Option<PathBuf> {
        let address = Url::parse(self.uri.as_deref()?).ok()?;
        let path = (address.scheme() == "file").then(|| address.to_file_path().ok())??;
        path.is_file().then_some(path)
    }

    fn of(fields: &Map<String, Value>) -> Option<Self> {
        let source = fields.get("source").and_then(Value::as_object);
        let source = source.unwrap_or(fields);
        let text = |keys: &[&str]| {
            keys.iter()
                .find_map(|key| source.get(*key).and_then(Value::as_str))
        };
        let mime_type = text(&["mimeType", "mime_type", "media_type"])?.to_ascii_lowercase();
        let meta = fields.get("_meta");
        let size = |key: &str| {
            let of_meta = || {
                let meta = meta?;
                meta.get(key)
            };
            fields.get(key).or_else(of_meta).and_then(Value::as_u64)
        };
        Some(Self {
            extension: match mime_type.as_str() {
                "image/png" => "png",
                "image/jpeg" => "jpg",
                "image/webp" => "webp",
                "image/gif" => "gif",
                _ => return None,
            },
            width: size("width"),
            height: size("height"),
            uri: fields.get("uri").and_then(Value::as_str).map(str::to_owned),
            data: text(&["data"]).unwrap_or_default().to_owned(),
            mime_type,
        })
    }
}

pub(super) fn is_image(fields: &Map<String, Value>) -> bool {
    fields.get("type").and_then(Value::as_str) == Some("image")
}

pub(super) fn images_in(value: Option<&Value>) -> Vec<ReceivedImage> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .flat_map(|item| images_in(Some(item)))
            .collect(),
        Some(Value::Object(fields)) if is_image(fields) => {
            ReceivedImage::of(fields).into_iter().collect()
        }
        Some(Value::Object(fields)) => ["content", "result", "output", "resource"]
            .into_iter()
            .flat_map(|key| images_in(fields.get(key)))
            .collect(),
        _ => Vec::new(),
    }
}
