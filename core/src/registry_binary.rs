use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use anyhow::{bail, ensure};
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

use crate::registry::Harness;
use crate::registry_catalog::CatalogBinary;

const EXECUTABLE_SIZE_LIMIT: u64 = 256 * 1024 * 1024;

pub(super) async fn resolve_binary(
    binary: &CatalogBinary,
    binary_root: Option<&Path>,
    sha256: Option<&str>,
    config_root: &Path,
    user_args: &[String],
    user_env: &BTreeMap<String, String>,
) -> anyhow::Result<Harness> {
    let Some(root) = binary_root else {
        bail!("registry binary root is required");
    };
    let Some(expected) = sha256 else {
        bail!("registry binary sha256 is required");
    };
    ensure!(
        expected.len() == 64 && expected.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "registry binary sha256 is invalid"
    );
    let root = if root.is_absolute() {
        root.to_owned()
    } else {
        config_root.join(root)
    };
    let root = tokio::fs::canonicalize(root)
        .await
        .map_err(|_| anyhow::anyhow!("registry binary root cannot be resolved"))?;
    ensure!(
        tokio::fs::metadata(&root)
            .await
            .is_ok_and(|metadata| metadata.is_dir()),
        "registry binary root cannot be resolved"
    );
    let relative = validate_command(&binary.cmd)?;
    let executable = tokio::fs::canonicalize(root.join(relative))
        .await
        .map_err(|_| anyhow::anyhow!("registry binary cannot be resolved"))?;
    ensure!(
        executable.starts_with(&root),
        "registry binary escapes its root"
    );
    ensure!(
        tokio::fs::metadata(&executable)
            .await
            .is_ok_and(|metadata| metadata.is_file()),
        "registry binary must be a regular file"
    );
    verify_digest_path(&executable, expected).await?;
    let command = executable
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("registry binary is not valid UTF-8"))?
        .to_owned();
    let mut args = binary.args.clone();
    args.extend(user_args.iter().cloned());
    let mut env = binary.env.clone();
    for (name, value) in user_env {
        env.insert(name.clone(), value.clone());
    }
    Ok(Harness::Stdio {
        command,
        args,
        env,
        binary_sha256: Some(expected.to_ascii_lowercase()),
        login: None,
        consumer_subscription: false,
    })
}

pub(crate) async fn verify_executable(command: &str, expected: &str) -> anyhow::Result<()> {
    verify_digest_path(Path::new(command), expected).await
}

async fn verify_digest_path(path: &Path, expected: &str) -> anyhow::Result<()> {
    let digest = digest_file(path).await?;
    ensure!(
        digest.eq_ignore_ascii_case(expected),
        "registry binary sha256 mismatch"
    );
    Ok(())
}

async fn digest_file(path: &Path) -> anyhow::Result<String> {
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|_| anyhow::anyhow!("registry binary cannot be resolved"))?;
    let mut digest = Sha256::new();
    let mut buffer = vec![0; 32 * 1024];
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        total += read as u64;
        ensure!(
            total <= EXECUTABLE_SIZE_LIMIT,
            "registry binary exceeds the size limit"
        );
        digest.update(&buffer[..read]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn validate_command(command: &str) -> anyhow::Result<PathBuf> {
    ensure!(
        !command.is_empty() && !command.contains('\\') && !command.contains(':'),
        "registry binary command is invalid"
    );
    let path = Path::new(command);
    ensure!(!path.is_absolute(), "registry binary command is invalid");
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => normalized.push(part),
            _ => bail!("registry binary command is invalid"),
        }
    }
    ensure!(
        !normalized.as_os_str().is_empty(),
        "registry binary command is invalid"
    );
    Ok(normalized)
}

pub(super) fn platform_key() -> String {
    let os = match std::env::consts::OS {
        "macos" => "darwin",
        os => os,
    };
    format!("{}-{}", os, std::env::consts::ARCH)
}
