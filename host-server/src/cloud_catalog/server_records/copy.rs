use std::path::Path;

use super::ServerRecords;

impl ServerRecords {
    pub(crate) async fn of_database(path: &Path) -> anyhow::Result<Self> {
        Ok(Self::new(
            crate::cloud_catalog::store::open(path).await?.db(),
        ))
    }

    pub(crate) async fn copy_into(&self, path: &Path) -> anyhow::Result<()> {
        toasty::sql::statement("VACUUM INTO ?1")
            .bind(path.display().to_string())
            .exec(&mut self.db())
            .await?;
        Ok(())
    }
}
