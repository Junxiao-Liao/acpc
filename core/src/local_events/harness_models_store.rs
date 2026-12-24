use std::collections::BTreeMap;

use acpc_protocol::capabilities::{SessionConfigChoice, SessionModel};
use anyhow::ensure;

use super::config_store::nullable_text;
use super::database::{LocalEventStore, immediate_transaction, now_ms};
use super::orm;

impl LocalEventStore {
    pub async fn list_harness_models(&self, harness_id: &str) -> anyhow::Result<Vec<SessionModel>> {
        let mut db = self.db();
        let rows = orm::HarnessModelRow::filter_by_harness_id(harness_id.to_owned())
            .order_by(orm::HarnessModelRow::fields().position().asc())
            .exec(&mut db)
            .await?;
        let mut models = Vec::new();
        for row in rows {
            models.push(SessionModel {
                id: row.model_id,
                name: row.name,
                description: row.description,
            });
        }
        Ok(models)
    }

    pub async fn list_all_harness_models(
        &self,
    ) -> anyhow::Result<BTreeMap<String, Vec<SessionModel>>> {
        let mut db = self.db();
        let rows = orm::HarnessModelRow::all()
            .order_by((
                orm::HarnessModelRow::fields().harness_id().asc(),
                orm::HarnessModelRow::fields().position().asc(),
            ))
            .exec(&mut db)
            .await?;
        let mut by_harness: BTreeMap<String, Vec<SessionModel>> = BTreeMap::new();
        for row in rows {
            by_harness
                .entry(row.harness_id)
                .or_default()
                .push(SessionModel {
                    id: row.model_id,
                    name: row.name,
                    description: row.description,
                });
        }
        Ok(by_harness)
    }

    pub async fn replace_harness_models(
        &self,
        harness_id: &str,
        models: Vec<SessionModel>,
    ) -> anyhow::Result<()> {
        let harness_id = harness_id.to_owned();
        self.write_exclusively(async move |mut db| {
            replace_harness_models_tx(&mut db, harness_id, models).await
        })
        .await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn list_all_harness_effort_options(
        &self,
    ) -> anyhow::Result<BTreeMap<String, Vec<SessionConfigChoice>>> {
        let mut db = self.db();
        let rows = orm::HarnessEffortOptionRow::all()
            .order_by((
                orm::HarnessEffortOptionRow::fields().harness_id().asc(),
                orm::HarnessEffortOptionRow::fields().position().asc(),
            ))
            .exec(&mut db)
            .await?;
        let mut by_harness: BTreeMap<String, Vec<SessionConfigChoice>> = BTreeMap::new();
        for row in rows {
            by_harness
                .entry(row.harness_id)
                .or_default()
                .push(SessionConfigChoice {
                    value: row.option_value,
                    name: row.name,
                    description: row.description,
                    group: row.option_group,
                });
        }
        Ok(by_harness)
    }

    pub async fn replace_harness_effort_options(
        &self,
        harness_id: &str,
        options: Vec<SessionConfigChoice>,
    ) -> anyhow::Result<()> {
        let harness_id = harness_id.to_owned();
        self.write_exclusively(async move |mut db| {
            replace_harness_effort_options_tx(&mut db, harness_id, options).await
        })
        .await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn list_harness_model_effort_options(
        &self,
        harness_id: &str,
        model_id: &str,
    ) -> anyhow::Result<Option<Vec<SessionConfigChoice>>> {
        let mut db = self.db();
        let probe = orm::HarnessModelEffortProbeRow::filter(
            orm::HarnessModelEffortProbeRow::fields()
                .harness_id()
                .eq(harness_id.to_owned())
                .and(
                    orm::HarnessModelEffortProbeRow::fields()
                        .model_id()
                        .eq(model_id.to_owned()),
                ),
        )
        .first()
        .exec(&mut db)
        .await?;
        if probe.is_none() {
            return Ok(None);
        }
        Ok(Some(
            query_model_effort_options(&mut db, harness_id, model_id).await?,
        ))
    }

    pub async fn list_all_harness_model_effort_options(
        &self,
    ) -> anyhow::Result<BTreeMap<String, BTreeMap<String, Vec<SessionConfigChoice>>>> {
        let mut db = self.db();
        let probes = orm::HarnessModelEffortProbeRow::all()
            .order_by((
                orm::HarnessModelEffortProbeRow::fields().harness_id().asc(),
                orm::HarnessModelEffortProbeRow::fields().model_id().asc(),
            ))
            .exec(&mut db)
            .await?;
        let mut by_harness = BTreeMap::new();
        for probe in probes {
            let options =
                query_model_effort_options(&mut db, &probe.harness_id, &probe.model_id).await?;
            by_harness
                .entry(probe.harness_id)
                .or_insert_with(BTreeMap::new)
                .insert(probe.model_id, options);
        }
        Ok(by_harness)
    }

    pub async fn replace_harness_model_effort_options(
        &self,
        harness_id: &str,
        model_id: &str,
        options: Vec<SessionConfigChoice>,
    ) -> anyhow::Result<()> {
        ensure!(
            !harness_id.trim().is_empty() && !model_id.trim().is_empty(),
            "model effort option keys must not be empty"
        );
        let harness_id = harness_id.trim().to_owned();
        let model_id = model_id.trim().to_owned();
        self.write_exclusively(async move |mut db| {
            replace_harness_model_effort_options_tx(&mut db, harness_id, model_id, options).await
        })
        .await?;
        self.changes.send_replace(());
        Ok(())
    }
}

async fn query_model_effort_options(
    db: &mut toasty::Db,
    harness_id: &str,
    model_id: &str,
) -> anyhow::Result<Vec<SessionConfigChoice>> {
    let rows = orm::HarnessModelEffortOptionRow::filter(
        orm::HarnessModelEffortOptionRow::fields()
            .harness_id()
            .eq(harness_id.to_owned())
            .and(
                orm::HarnessModelEffortOptionRow::fields()
                    .model_id()
                    .eq(model_id.to_owned()),
            ),
    )
    .order_by(orm::HarnessModelEffortOptionRow::fields().position().asc())
    .exec(db)
    .await?;
    let mut options = Vec::new();
    for row in rows {
        options.push(SessionConfigChoice {
            value: row.option_value,
            name: row.name,
            description: row.description,
            group: row.option_group,
        });
    }
    Ok(options)
}

async fn harness_present(
    executor: &mut dyn toasty::Executor,
    harness_id: &str,
) -> anyhow::Result<bool> {
    let rows = toasty::sql::query("SELECT 1 FROM harnesses WHERE harness_id = ?1")
        .bind(harness_id)
        .exec(executor)
        .await?;
    Ok(!rows.is_empty())
}

async fn replace_harness_model_effort_options_tx(
    db: &mut toasty::Db,
    harness_id: String,
    model_id: String,
    options: Vec<SessionConfigChoice>,
) -> anyhow::Result<()> {
    let mut transaction = immediate_transaction(db).await?;
    if !harness_present(&mut transaction, &harness_id).await? {
        transaction.commit().await?;
        return Ok(());
    }
    orm::HarnessModelEffortOptionRow::filter(
        orm::HarnessModelEffortOptionRow::fields()
            .harness_id()
            .eq(harness_id.clone())
            .and(
                orm::HarnessModelEffortOptionRow::fields()
                    .model_id()
                    .eq(model_id.clone()),
            ),
    )
    .delete()
    .exec(&mut transaction)
    .await?;
    let mut seen_values = std::collections::HashMap::new();
    for (index, option) in options.into_iter().enumerate() {
        let value = option.value.trim();
        if value.is_empty() {
            continue;
        }
        seen_values.insert(value.to_owned(), (index, option));
    }
    let mut ordered: Vec<(usize, String, SessionConfigChoice)> = seen_values
        .into_iter()
        .map(|(value, (index, option))| (index, value, option))
        .collect();
    ordered.sort_by_key(|(index, _, _)| *index);
    for (index, value, option) in ordered {
        let name = if option.name.trim().is_empty() {
            value.clone()
        } else {
            option.name.trim().to_owned()
        };
        orm::HarnessModelEffortOptionRow::create()
            .harness_id(harness_id.clone())
            .model_id(model_id.clone())
            .position(index as i64)
            .option_value(value)
            .name(name)
            .description(nullable_text(option.description.as_deref()))
            .option_group(nullable_text(option.group.as_deref()))
            .exec(&mut transaction)
            .await?;
    }
    orm::HarnessModelEffortProbeRow::upsert_by_harness_id_and_model_id(harness_id, model_id)
        .probed_at_ms(now_ms()?)
        .exec(&mut transaction)
        .await?;
    transaction.commit().await?;
    Ok(())
}

async fn replace_harness_models_tx(
    db: &mut toasty::Db,
    harness_id: String,
    models: Vec<SessionModel>,
) -> anyhow::Result<()> {
    let mut transaction = immediate_transaction(db).await?;
    if !harness_present(&mut transaction, &harness_id).await? {
        transaction.commit().await?;
        return Ok(());
    }
    orm::HarnessModelRow::filter_by_harness_id(harness_id.clone())
        .delete()
        .exec(&mut transaction)
        .await?;
    let mut seen_ids = std::collections::HashMap::new();
    for (index, model) in models.into_iter().enumerate() {
        let id = model.id.trim();
        if id.is_empty() {
            continue;
        }
        seen_ids.insert(id.to_owned(), (index, model));
    }
    let mut ordered: Vec<(usize, String, SessionModel)> = seen_ids
        .into_iter()
        .map(|(id, (index, model))| (index, id, model))
        .collect();
    ordered.sort_by_key(|(index, _, _)| *index);
    for (index, id, model) in ordered {
        let name = if model.name.trim().is_empty() {
            id.clone()
        } else {
            model.name.trim().to_owned()
        };
        orm::HarnessModelRow::create()
            .harness_id(harness_id.clone())
            .model_id(id)
            .position(index as i64)
            .name(name)
            .description(nullable_text(model.description.as_deref()))
            .exec(&mut transaction)
            .await?;
    }
    transaction.commit().await?;
    Ok(())
}

async fn replace_harness_effort_options_tx(
    db: &mut toasty::Db,
    harness_id: String,
    options: Vec<SessionConfigChoice>,
) -> anyhow::Result<()> {
    let mut transaction = immediate_transaction(db).await?;
    if !harness_present(&mut transaction, &harness_id).await? {
        transaction.commit().await?;
        return Ok(());
    }
    orm::HarnessEffortOptionRow::filter_by_harness_id(harness_id.clone())
        .delete()
        .exec(&mut transaction)
        .await?;
    let mut seen_values = std::collections::HashMap::new();
    for (index, option) in options.into_iter().enumerate() {
        let value = option.value.trim();
        if value.is_empty() {
            continue;
        }
        seen_values.insert(value.to_owned(), (index, option));
    }
    let mut ordered: Vec<(usize, String, SessionConfigChoice)> = seen_values
        .into_iter()
        .map(|(value, (index, option))| (index, value, option))
        .collect();
    ordered.sort_by_key(|(index, _, _)| *index);
    for (index, value, option) in ordered {
        let name = if option.name.trim().is_empty() {
            value.clone()
        } else {
            option.name.trim().to_owned()
        };
        orm::HarnessEffortOptionRow::create()
            .harness_id(harness_id.clone())
            .position(index as i64)
            .option_value(value)
            .name(name)
            .description(nullable_text(option.description.as_deref()))
            .option_group(nullable_text(option.group.as_deref()))
            .exec(&mut transaction)
            .await?;
    }
    transaction.commit().await?;
    Ok(())
}
