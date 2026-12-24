use acpc_core::DEFAULT_MODEL_EFFORT_KEY;
use acpc_protocol::orchestration::Tier;
use rust_i18n::t;

use crate::strings::tiers;
use crate::tui_app::overlay_state::{ModelPickerState, ModelPickerTarget, non_empty};
use crate::tui_app::text_input::TextInput;
use crate::tui_app::tiers_state::TiersScreen;

pub(crate) fn build_tier_model_picker(
    screen: &TiersScreen,
    tier: Tier,
    harness_id: &str,
) -> ModelPickerState {
    let mut models = screen
        .harness_models
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let inherit_label = match screen
        .draft
        .defaults
        .get(harness_id)
        .map(|default| default.model.as_str())
    {
        Some(model) if !model.is_empty() => {
            t!(tiers::INHERIT_HARNESS_DEFAULT_MODEL, model = model).into_owned()
        }
        _ => t!(tiers::INHERIT_HARNESS_DEFAULT).into_owned(),
    };
    models.insert(
        0,
        acpc_protocol::capabilities::SessionModel {
            id: String::new(),
            name: inherit_label,
            description: None,
        },
    );
    let fallback_effort_options = screen
        .harness_effort_options
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let model_effort_options = screen
        .harness_model_effort_options
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let mut model_efforts = screen
        .harness_model_efforts
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let current = screen.draft.model(tier);
    let model = non_empty(current).unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
    if let Some(effort) = non_empty(screen.draft.effort(tier)) {
        model_efforts.insert(model.clone(), effort);
    } else if let Some(effort) = screen.harness_current_effort.get(harness_id).cloned() {
        let has_saved_effort = model_efforts.contains_key(&model)
            || model_efforts.contains_key(DEFAULT_MODEL_EFFORT_KEY);
        if !has_saved_effort {
            model_efforts.insert(model.clone(), effort);
        }
    }
    let mut picker = ModelPickerState {
        title: t!(
            tiers::PICKER_TITLE_TIER,
            tier = tier.label(),
            harness = harness_id
        )
        .into_owned(),
        harness_id: harness_id.to_owned(),
        models,
        current_model: non_empty(current),
        effort_options: fallback_effort_options.clone(),
        fallback_effort_options,
        model_effort_options,
        model_efforts,
        probing_model: None,
        effort_selected: 0,
        loading: false,
        query: TextInput::default(),
        selected: 0,
        scroll: 0,
        target: ModelPickerTarget::TierModel(tier),
        return_overlay: None,
    };
    picker.sync_effort_to_highlighted();
    picker.loading = screen.catalog_stale(harness_id) || !picker.highlighted_model_probed();
    picker
}

pub(crate) fn build_default_model_picker(
    screen: &TiersScreen,
    index: usize,
    harness_id: &str,
    harness: &acpc_core::Harness,
) -> ModelPickerState {
    let mut models = screen
        .harness_models
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    models.insert(
        0,
        acpc_protocol::capabilities::SessionModel {
            id: String::new(),
            name: t!(tiers::AGENT_DEFAULT).into_owned(),
            description: None,
        },
    );
    let fallback_effort_options = screen
        .harness_effort_options
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let model_effort_options = screen
        .harness_model_effort_options
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let mut model_efforts = screen
        .harness_model_efforts
        .get(harness_id)
        .cloned()
        .unwrap_or_default();
    let draft_default = screen.draft.defaults.get(harness_id);
    if let Some(default) = draft_default
        && let Some(effort) = non_empty(&default.effort)
    {
        let model =
            non_empty(&default.model).unwrap_or_else(|| DEFAULT_MODEL_EFFORT_KEY.to_owned());
        model_efforts.insert(model, effort);
    }
    let mut picker = ModelPickerState {
        title: t!(tiers::PICKER_TITLE_DEFAULT, harness = harness_id).into_owned(),
        harness_id: harness_id.to_owned(),
        models,
        current_model: harness.default_model.clone(),
        effort_options: fallback_effort_options.clone(),
        fallback_effort_options,
        model_effort_options,
        model_efforts,
        probing_model: None,
        effort_selected: 0,
        loading: false,
        query: TextInput::default(),
        selected: 0,
        scroll: 0,
        target: ModelPickerTarget::HarnessDefault {
            harness_id_index: index,
        },
        return_overlay: None,
    };
    picker.sync_effort_to_highlighted();
    picker.loading = screen.catalog_stale(harness_id) || !picker.highlighted_model_probed();
    picker
}
