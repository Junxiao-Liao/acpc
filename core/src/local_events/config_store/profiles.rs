use acpc_protocol::orchestration::Tier;

use super::nullable_text;
use super::tier_setup::{candidate_from_columns, optional_text, usable_candidates};
use crate::local_events::database::{LocalEventStore, immediate_transaction};
use crate::local_events::orm;
use crate::registry::{
    DelegationPolicy, FusionProfile, TierCandidate, TierMode, validate_profile_name,
};

impl LocalEventStore {
    pub async fn list_profiles(&self) -> anyhow::Result<Vec<FusionProfile>> {
        let mut db = self.db();
        let rows = orm::FusionProfileRow::all()
            .order_by(orm::FusionProfileRow::fields().profile_name().asc())
            .exec(&mut db)
            .await?;
        let mut profiles = Vec::new();
        for row in rows {
            let middle_candidates =
                load_profile_candidates(&mut db, &row.profile_name, Tier::Middle).await?;
            let worker_candidates =
                load_profile_candidates(&mut db, &row.profile_name, Tier::Worker).await?;
            profiles.push(FusionProfile {
                name: row.profile_name,
                tier_mode: TierMode::parse(&row.tier_mode)
                    .ok_or_else(|| anyhow::anyhow!("stored profile tier mode is invalid"))?,
                lead_harness: row.lead_harness_id,
                lead_model: row.lead_model_id,
                middle_candidates,
                worker_candidates,
                delegation_policy: DelegationPolicy::parse(&row.layering_policy).ok_or_else(
                    || anyhow::anyhow!("stored profile delegation policy is invalid"),
                )?,
            });
        }
        Ok(profiles)
    }

    pub async fn save_profile(&self, profile: &FusionProfile) -> anyhow::Result<()> {
        validate_profile_name(&profile.name)?;
        let profile = profile.clone();
        self.write_exclusively(async move |mut db| {
            let mut transaction = immediate_transaction(&mut db).await?;
            let name = profile.name.trim();
            orm::FusionProfileRow::upsert_by_profile_name(name.to_owned())
                .tier_mode(profile.tier_mode.as_str().to_owned())
                .lead_harness_id(profile.lead_harness.clone())
                .lead_model_id(nullable_text(profile.lead_model.as_deref()))
                .layering_policy(profile.delegation_policy.as_str().to_owned())
                .exec(&mut transaction)
                .await?;
            for (tier, candidates) in [
                (Tier::Middle, &profile.middle_candidates),
                (Tier::Worker, &profile.worker_candidates),
            ] {
                store_profile_candidates(&mut transaction, name, tier, candidates).await?;
            }
            transaction.commit().await?;
            Ok(())
        })
        .await?;
        self.changes.send_replace(());
        Ok(())
    }

    pub async fn delete_profile(&self, name: &str) -> anyhow::Result<bool> {
        let name = name.to_owned();
        let deleted = self
            .write_exclusively(async move |mut db| {
                let deleted = orm::FusionProfileRow::filter_by_profile_name(name)
                    .delete()
                    .affected_count()
                    .exec(&mut db)
                    .await?;
                Ok(deleted)
            })
            .await?;
        if deleted > 0 {
            self.changes.send_replace(());
        }
        Ok(deleted > 0)
    }
}

async fn load_profile_candidates(
    executor: &mut dyn toasty::Executor,
    profile_name: &str,
    tier: Tier,
) -> anyhow::Result<Vec<TierCandidate>> {
    let rows = orm::FusionProfileCandidateRow::filter(
        orm::FusionProfileCandidateRow::fields()
            .profile_name()
            .eq(profile_name.to_owned())
            .and(
                orm::FusionProfileCandidateRow::fields()
                    .tier()
                    .eq(tier.as_str().to_owned()),
            ),
    )
    .order_by(orm::FusionProfileCandidateRow::fields().position().asc())
    .exec(executor)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| TierCandidate {
            note: optional_text(&row.note),
            ..candidate_from_columns(row.harness_id, &row.model_id, &row.effort, row.intelligence)
        })
        .collect())
}

async fn store_profile_candidates(
    executor: &mut dyn toasty::Executor,
    profile_name: &str,
    tier: Tier,
    candidates: &[TierCandidate],
) -> anyhow::Result<()> {
    let candidates = usable_candidates(executor, candidates).await?;
    orm::FusionProfileCandidateRow::filter(
        orm::FusionProfileCandidateRow::fields()
            .profile_name()
            .eq(profile_name.to_owned())
            .and(
                orm::FusionProfileCandidateRow::fields()
                    .tier()
                    .eq(tier.as_str().to_owned()),
            ),
    )
    .delete()
    .exec(&mut *executor)
    .await?;
    for (position, candidate) in (0_i64..).zip(candidates) {
        orm::FusionProfileCandidateRow::create()
            .profile_name(profile_name.to_owned())
            .tier(tier.as_str().to_owned())
            .position(position)
            .harness_id(candidate.harness_id)
            .model_id(candidate.model_id.unwrap_or_default())
            .effort(candidate.effort.unwrap_or_default())
            .intelligence(i64::from(candidate.intelligence))
            .note(candidate.note.unwrap_or_default())
            .exec(&mut *executor)
            .await?;
    }
    Ok(())
}
