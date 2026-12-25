use super::database::{LocalEventStore, now_ms};
use super::orm;

pub const PROMPT_HISTORY_LIMIT: usize = 200;

impl LocalEventStore {
    pub async fn load_prompt_history(&self, cwd: &str) -> anyhow::Result<Vec<String>> {
        let mut db = self.db();
        let rows =
            orm::PromptHistoryRow::filter(orm::PromptHistoryRow::fields().cwd().eq(cwd.to_owned()))
                .order_by((
                    orm::PromptHistoryRow::fields().created_at_ms().desc(),
                    orm::PromptHistoryRow::fields().rowid().desc(),
                ))
                .limit(PROMPT_HISTORY_LIMIT)
                .exec(&mut db)
                .await?;
        let mut prompts: Vec<String> = rows.into_iter().map(|row| row.prompt).collect();
        prompts.reverse();
        Ok(prompts)
    }

    pub async fn append_prompt_history(&self, cwd: &str, prompt: &str) -> anyhow::Result<()> {
        let trimmed = prompt.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let cwd = cwd.to_owned();
        let prompt = prompt.to_owned();
        self.write_exclusively(move |db| append_prompt(db, cwd, prompt))
            .await
    }
}

async fn append_prompt(mut db: toasty::Db, cwd: String, prompt: String) -> anyhow::Result<()> {
    let latest =
        orm::PromptHistoryRow::filter(orm::PromptHistoryRow::fields().cwd().eq(cwd.clone()))
            .order_by((
                orm::PromptHistoryRow::fields().created_at_ms().desc(),
                orm::PromptHistoryRow::fields().rowid().desc(),
            ))
            .first()
            .exec(&mut db)
            .await?;
    if latest.is_some_and(|row| row.prompt == prompt) {
        return Ok(());
    }
    orm::PromptHistoryRow::create()
        .cwd(cwd.clone())
        .prompt(prompt)
        .created_at_ms(now_ms()?)
        .exec(&mut db)
        .await?;
    toasty::sql::statement(
        "DELETE FROM prompt_history WHERE cwd = ?1 AND rowid NOT IN (SELECT rowid FROM prompt_history WHERE cwd = ?1 ORDER BY created_at_ms DESC, rowid DESC LIMIT ?2)",
    )
    .bind(cwd)
    .bind(i64::try_from(PROMPT_HISTORY_LIMIT)?)
    .exec(&mut db)
    .await?;
    Ok(())
}
