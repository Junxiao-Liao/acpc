use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::Context;
use rust_i18n::t;
use serde_json::{Map, Value};
use uuid::Uuid;

use super::switches::{PrivateFile, UserConfig};
use crate::orchestration::temp_artifacts::{
    HARNESS_CONFIG_DIRECTORY_PREFIX, artifact_directory, scavenge_orphans_once, write_pid_marker,
};
use crate::private_fs::{create_private_dir_all, write_private_file};
use crate::strings::native_delegation::{USER_CONFIG_NOT_AN_OBJECT, USER_CONFIG_UNREADABLE};

pub(super) struct WrittenFile {
    pub path: String,
    pub directory: PrivateDirectory,
}

pub(crate) struct PrivateDirectory(PathBuf);

impl Drop for PrivateDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn write_file(
    file: &PrivateFile,
    env: &BTreeMap<String, String>,
) -> anyhow::Result<WrittenFile> {
    let content = match &file.copy_of {
        Some(config) => copied_config(config, env)?,
        None => file.content.clone(),
    };
    scavenge_orphans_once();
    let name = format!("{HARNESS_CONFIG_DIRECTORY_PREFIX}{}", Uuid::new_v4());
    let directory = PrivateDirectory(artifact_directory(&name));
    create_private_dir_all(&directory.0)?;
    write_pid_marker(&directory.0)?;
    let path = directory.0.join(&file.name);
    write_private_file(&path, content.as_bytes())?;
    Ok(WrittenFile {
        path: path.display().to_string(),
        directory,
    })
}

fn copied_config(config: &UserConfig, env: &BTreeMap<String, String>) -> anyhow::Result<String> {
    let mut values = match user_config_path(config, env) {
        Some(path) => {
            let text = std::fs::read_to_string(path)
                .with_context(|| t!(USER_CONFIG_UNREADABLE).to_string())?;
            parsed_config(&text)?
        }
        None => Map::new(),
    };
    values.extend(config.set.clone());
    Ok(serde_json::to_string_pretty(&values)?)
}

fn parsed_config(text: &str) -> anyhow::Result<Map<String, Value>> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match jsonc_parser::parse_to_serde_value::<Value>(text, &jsonc_parser::ParseOptions::default())
        .with_context(|| t!(USER_CONFIG_UNREADABLE).to_string())?
    {
        Value::Object(values) => Ok(values),
        _ => anyhow::bail!(t!(USER_CONFIG_NOT_AN_OBJECT).to_string()),
    }
}

fn user_config_path(config: &UserConfig, env: &BTreeMap<String, String>) -> Option<PathBuf> {
    let configured = |name: &str| env.get(name).map(PathBuf::from);
    let own_home = configured("HOME");
    let shared_config = own_home.is_none().then(dirs::config_dir).flatten();
    let dot_config = own_home
        .or_else(dirs::home_dir)
        .map(|home| home.join(".config"));
    [
        configured("XDG_CONFIG_HOME"),
        configured("APPDATA"),
        dot_config,
        shared_config,
    ]
    .into_iter()
    .flatten()
    .map(|directory| directory.join(&config.path))
    .find(|path| path.exists())
}
