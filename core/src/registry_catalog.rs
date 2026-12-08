use std::collections::BTreeMap;

use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct Catalog {
    #[serde(default)]
    pub agents: Vec<CatalogAgent>,
}

#[derive(Deserialize)]
pub(crate) struct CatalogAgent {
    pub id: String,
    pub version: String,
    #[serde(default)]
    pub distribution: CatalogDistribution,
}

#[derive(Default, Deserialize)]
pub(crate) struct CatalogDistribution {
    pub binary: Option<BTreeMap<String, CatalogBinary>>,
    pub npx: Option<CatalogPackage>,
    pub uvx: Option<CatalogPackage>,
}

#[derive(Deserialize)]
pub(crate) struct CatalogBinary {
    pub cmd: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Deserialize)]
pub(crate) struct CatalogPackage {
    pub package: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}
