use std::collections::BTreeMap;

use anyhow::{bail, ensure};

use crate::registry::Harness;
use crate::registry_catalog::CatalogPackage;

pub(super) fn resolve_npx(
    package: &CatalogPackage,
    version: &str,
    user_args: &[String],
    user_env: &BTreeMap<String, String>,
) -> anyhow::Result<Harness> {
    let (name, package_version) = split_npm(&package.package)?;
    let pin = resolve_pin(package_version, version)?;
    semver::Version::parse(version)
        .map_err(|_| anyhow::anyhow!("registry package pin is invalid"))?;
    let mut args = vec![
        "--yes".to_owned(),
        "--ignore-scripts".to_owned(),
        "--".to_owned(),
        format!("{name}@{pin}"),
    ];
    args.extend(package.args.iter().cloned());
    args.extend(user_args.iter().cloned());
    Ok(Harness::Stdio {
        command: "npx".to_owned(),
        args,
        env: merged_env(&package.env, user_env),
        binary_sha256: None,
        login: None,
        consumer_subscription: false,
    })
}

pub(super) fn resolve_uvx(
    package: &CatalogPackage,
    version: &str,
    user_args: &[String],
    user_env: &BTreeMap<String, String>,
) -> anyhow::Result<Harness> {
    let (name, package_version) = split_uvx(&package.package)?;
    let pin = resolve_pin(package_version, version)?;
    validate_version(version)?;
    let mut args = vec![
        "--from".to_owned(),
        format!("{name}=={pin}"),
        "--".to_owned(),
        name.to_owned(),
    ];
    args.extend(package.args.iter().cloned());
    args.extend(user_args.iter().cloned());
    Ok(Harness::Stdio {
        command: "uvx".to_owned(),
        args,
        env: merged_env(&package.env, user_env),
        binary_sha256: None,
        login: None,
        consumer_subscription: false,
    })
}

fn merged_env(
    catalog: &BTreeMap<String, String>,
    user: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut merged = catalog.clone();
    for (name, value) in user {
        merged.insert(name.clone(), value.clone());
    }
    merged
}

fn resolve_pin(package_version: Option<&str>, version: &str) -> anyhow::Result<String> {
    match package_version {
        Some(pin) if pin == version => Ok(pin.to_owned()),
        Some(_) => bail!("registry package pin mismatch"),
        None => Ok(version.to_owned()),
    }
}

fn split_npm(package: &str) -> anyhow::Result<(String, Option<&str>)> {
    validate_package_text(package)?;
    if let Some(rest) = package.strip_prefix('@') {
        let Some((scope, rest)) = rest.split_once('/') else {
            bail!("registry package pin is invalid");
        };
        validate_name(scope)?;
        if rest.contains('/') {
            bail!("registry package pin is invalid");
        }
        if let Some((name, version)) = rest.rsplit_once('@') {
            validate_name(name)?;
            validate_version(version)?;
            return Ok((format!("@{scope}/{name}"), Some(version)));
        }
        validate_name(rest)?;
        return Ok((package.to_owned(), None));
    }
    if package.contains('/') {
        bail!("registry package pin is invalid");
    }
    if let Some((name, version)) = package.rsplit_once('@') {
        validate_name(name)?;
        validate_version(version)?;
        return Ok((name.to_owned(), Some(version)));
    }
    validate_name(package)?;
    Ok((package.to_owned(), None))
}

fn split_uvx(package: &str) -> anyhow::Result<(&str, Option<&str>)> {
    validate_package_text(package)?;
    if package.contains('/') {
        bail!("registry package pin is invalid");
    }
    let (name, version) = if let Some((name, version)) = package.split_once("==") {
        (name, Some(version))
    } else if let Some((name, version)) = package.rsplit_once('@') {
        (name, Some(version))
    } else {
        (package, None)
    };
    validate_name(name)?;
    if let Some(version) = version {
        validate_version(version)?;
    }
    Ok((name, version))
}

fn validate_package_text(package: &str) -> anyhow::Result<()> {
    let first = package.chars().next();
    ensure!(
        !package.is_empty()
            && !package.chars().any(char::is_whitespace)
            && first.is_some_and(|character| character != '-' && character != '.')
            && !package.starts_with("git+")
            && !package.contains("://"),
        "registry package pin is invalid"
    );
    Ok(())
}

fn validate_name(name: &str) -> anyhow::Result<()> {
    let mut characters = name.chars();
    let Some(first) = characters.next() else {
        bail!("registry package pin is invalid");
    };
    ensure!(
        (first.is_ascii_lowercase() || first.is_ascii_digit())
            && characters.all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '-' | '.' | '_')
            }),
        "registry package pin is invalid"
    );
    Ok(())
}

fn validate_version(version: &str) -> anyhow::Result<()> {
    let mut characters = version.chars();
    let Some(first) = characters.next() else {
        bail!("registry package pin is invalid");
    };
    ensure!(
        first.is_ascii_digit()
            && characters.all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '.' | '+' | '-')
            }),
        "registry package pin is invalid"
    );
    Ok(())
}
