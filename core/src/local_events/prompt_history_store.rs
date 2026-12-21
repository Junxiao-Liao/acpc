use anyhow::anyhow;

use super::database::{LocalEventStore, now_ms};

impl LocalEventStore {
    pub async fn load_prompt_history(
        &self,
        cwd: &str,
        limit: usize,
    ) -> anyhow::Result<Vec<String>> {
        let guard = self.config_read_connection().await?;
        let connection = guard
            .as_ref()
            .ok_or_else(|| anyhow!("database connection unavailable"))?;
        let mut rows = connection
            .query(
                "SELECT prompt FROM prompt_history WHERE cwd = ?1 ORDER BY created_at_ms DESC, rowid DESC LIMIT ?2",
                turso::params![cwd.to_owned(), limit as i64],
            )
            .await?;
        let mut prompts = Vec::new();
        while let Some(row) = rows.next().await? {
            prompts.push(row.get::<String>(0)?);
        }
        prompts.reverse();
        Ok(prompts)
    }

    pub async fn append_prompt_history(&self, cwd: &str, prompt: &str) -> anyhow::Result<()> {
        let trimmed = prompt.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let _guard = self.writer.lock().await;
        let connection = self.connection().await?;
        let mut rows = connection
            .query(
                "SELECT prompt FROM prompt_history WHERE cwd = ?1 ORDER BY created_at_ms DESC, rowid DESC LIMIT 1",
                turso::params![cwd.to_owned()],
            )
            .await?;
        if let Some(row) = rows.next().await? {
            let last: String = row.get(0)?;
            if last == prompt {
                return Ok(());
            }
        }
        connection
            .execute(
                "INSERT INTO prompt_history (cwd, prompt, created_at_ms) VALUES (?1, ?2, ?3)",
                turso::params![cwd.to_owned(), prompt.to_owned(), now_ms()?],
            )
            .await?;
        connection
            .execute(
                "DELETE FROM prompt_history WHERE cwd = ?1 AND rowid NOT IN (SELECT rowid FROM prompt_history WHERE cwd = ?1 ORDER BY created_at_ms DESC, rowid DESC LIMIT 200)",
                turso::params![cwd.to_owned()],
            )
            .await?;
        Ok(())
    }
}
