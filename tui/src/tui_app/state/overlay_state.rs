use std::collections::BTreeMap;

use acpc_core::DEFAULT_MODEL_EFFORT_KEY;
use acpc_protocol::capabilities::{SessionConfigChoice, SessionModel, filter_models};
use acpc_protocol::local_sessions::LocalSessionSummary;

use rust_i18n::t;
use uuid::Uuid;

pub(crate) use crate::tui_app::command_line::{format_cmd_line, non_empty};
use crate::tui_app::conversation_tree::TreeView;

use crate::strings::tiers;
use crate::tui_app::board_view::BoardView;
use crate::tui_app::bridge_overlay::BridgeOverlay;
use crate::tui_app::form_state::FormState;
use crate::tui_app::research_view::ResearchView;
use crate::tui_app::side_question::SideQuestionView;
use crate::tui_app::state::FocusedTranscriptItem;
use crate::tui_app::text_input::TextInput;
use crate::tui_app::worker_tree::WorkerKey;

pub(crate) use crate::tui_app::harness_form_state::{HarnessForm, HarnessFormRow, RunnerConsent};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ModelPickerTarget {
    TierModel(crate::tui_app::tiers_state::CandidateSlot),
    HarnessDefault { harness_id_index: usize },
    FormDefaultModel,
}

#[derive(Clone)]
pub(crate) struct ModelPickerState {
    pub title: String,
    pub harness_id: String,
    pub models: Vec<SessionModel>,
    pub current_model: Option<String>,
    pub effort_options: Vec<SessionConfigChoice>,
    pub fallback_effort_options: Vec<SessionConfigChoice>,
    pub model_effort_options: BTreeMap<String, Vec<SessionConfigChoice>>,
    pub model_efforts: BTreeMap<String, String>,
    pub probing_model: Option<String>,
    pub effort_selected: usize,
    pub effort_focused: bool,
    pub loading: bool,
    pub query: TextInput,
    pub selected: usize,
    pub scroll: usize,
    pub target: ModelPickerTarget,
    pub return_overlay: Option<Box<Overlay>>,
}

impl ModelPickerState {
    pub(crate) fn shown_models(&self) -> Vec<SessionModel> {
        let typed = self.query.value().trim();
        let current = self.current_model.as_deref();
        let mut models = filter_models(&self.models, current, typed).matches;
        if let Some(position) = models.iter().position(|model| model.id == typed) {
            let named_exactly = models.remove(position);
            models.insert(0, named_exactly);
        } else if !typed.is_empty() {
            models.push(SessionModel {
                id: typed.to_owned(),
                name: typed.to_owned(),
                description: Some(t!(tiers::PICKER_AS_TYPED).into_owned()),
            });
        }
        models
    }

    pub(crate) fn highlighted_model_id(&self) -> Option<String> {
        self.shown_models()
            .into_iter()
            .nth(self.selected)
            .map(|model| model.id)
    }

    pub(crate) fn highlighted_model_probed(&self) -> bool {
        self.highlighted_model_id().is_some_and(|model_id| {
            model_id.is_empty() || self.model_effort_options.contains_key(&model_id)
        })
    }

    pub(crate) fn sync_effort_to_highlighted(&mut self) {
        let Some(model_id) = self.highlighted_model_id() else {
            return;
        };
        self.effort_options = self
            .model_effort_options
            .get(&model_id)
            .cloned()
            .unwrap_or_else(|| self.fallback_effort_options.clone());
        if !self.effort_options.is_empty()
            && !self
                .effort_options
                .iter()
                .any(|choice| choice.value.is_empty())
        {
            self.effort_options.insert(
                0,
                acpc_protocol::capabilities::SessionConfigChoice {
                    value: String::new(),
                    name: t!(tiers::EFFORT_DEFAULT).into_owned(),
                    description: None,
                    group: None,
                },
            );
        }
        if self.effort_options.is_empty() {
            self.effort_focused = false;
        }
        let preferred = self
            .model_efforts
            .get(&model_id)
            .or_else(|| self.model_efforts.get(DEFAULT_MODEL_EFFORT_KEY))
            .cloned();
        self.effort_selected = preferred
            .as_deref()
            .and_then(|current| {
                self.effort_options.iter().position(|choice| {
                    choice.value.eq_ignore_ascii_case(current)
                        || choice.name.eq_ignore_ascii_case(current)
                })
            })
            .unwrap_or(0);
    }
}

fn session_matches(item: &LocalSessionSummary, query: &str) -> bool {
    let query = query.trim().to_ascii_lowercase();
    if query.is_empty() {
        return true;
    }
    item.id.to_string().contains(&query)
        || item.cwd.to_ascii_lowercase().contains(&query)
        || item
            .title
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase()
            .contains(&query)
        || item
            .harness
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase()
            .contains(&query)
}

pub(crate) fn matching_sessions<'a>(
    sessions: &'a [LocalSessionSummary],
    query: &'a str,
) -> impl Iterator<Item = &'a LocalSessionSummary> {
    sessions
        .iter()
        .filter(move |item| session_matches(item, query))
}

pub(crate) fn session_display_title(item: &LocalSessionSummary) -> String {
    let short = &item.id.to_string()[..8];
    item.title
        .as_deref()
        .filter(|text| !text.trim().is_empty())
        .map_or_else(|| format!("#{short}"), str::to_owned)
}

pub(crate) fn session_at_row(
    sessions: &[LocalSessionSummary],
    query: &str,
    row: usize,
) -> Option<Uuid> {
    matching_sessions(sessions, query)
        .nth(row.checked_sub(1)?)
        .map(|item| item.id)
}

pub(crate) fn session_summary_at_row<'a>(
    sessions: &'a [LocalSessionSummary],
    query: &'a str,
    row: usize,
) -> Option<&'a LocalSessionSummary> {
    matching_sessions(sessions, query).nth(row.checked_sub(1)?)
}

pub(crate) fn row_of_session(
    sessions: &[LocalSessionSummary],
    query: &str,
    id: Uuid,
) -> Option<usize> {
    matching_sessions(sessions, query)
        .position(|item| item.id == id)
        .map(|index| index + 1)
}

pub(crate) fn suggested_session_row(
    sessions: &[LocalSessionSummary],
    query: &str,
    open_session: Option<Uuid>,
) -> usize {
    matching_sessions(sessions, query)
        .position(|item| Some(item.id) != open_session && item.title.is_some())
        .map_or_else(
            || matching_sessions(sessions, query).count().min(1),
            |index| index + 1,
        )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SetupTab {
    Harnesses,
    Tiers,
}

impl SetupTab {
    pub(crate) fn toggle(self) -> Self {
        match self {
            Self::Harnesses => Self::Tiers,
            Self::Tiers => Self::Harnesses,
        }
    }
}

#[derive(Clone)]
pub(crate) struct SetupOverlay {
    pub active_tab: SetupTab,
    pub connect: crate::tui_app::connect_state::ConnectScreen,
    pub tiers: crate::tui_app::tiers_state::TiersScreen,
}

impl SetupOverlay {
    pub(crate) fn from_snapshot(
        active_tab: SetupTab,
        snapshot: crate::tui_app::background::SetupSnapshot,
        active_harness: &str,
        first_run: bool,
        refused_tiers: Option<Box<crate::tui_app::tiers_state::TiersScreen>>,
    ) -> Self {
        let mut connect = crate::tui_app::connect_state::ConnectScreen::from_snapshot(
            snapshot.clone(),
            first_run,
        );
        connect.loading = true;
        let mut tiers = refused_tiers.unwrap_or_else(|| {
            Box::new(crate::tui_app::tiers_state::TiersScreen::from_snapshot(
                snapshot,
                active_harness,
            ))
        });
        tiers.loading = true;
        Self {
            active_tab,
            connect,
            tiers: *tiers,
        }
    }

    pub(crate) fn apply_snapshot(
        &mut self,
        snapshot: crate::tui_app::background::SetupSnapshot,
        active_harness: &str,
    ) {
        self.connect.apply_snapshot(snapshot.clone());
        self.tiers.apply_snapshot(snapshot, active_harness);
    }

    pub(crate) fn active_status(&self) -> &str {
        match self.active_tab {
            SetupTab::Harnesses => &self.connect.status,
            SetupTab::Tiers => &self.tiers.status,
        }
    }

    pub(crate) fn set_status(&mut self, message: String, is_error: bool) {
        match self.active_tab {
            SetupTab::Harnesses => {
                self.connect.status = message;
                self.connect.status_is_error = is_error;
            }
            SetupTab::Tiers => {
                self.tiers.status = message;
                self.tiers.status_is_error = is_error;
            }
        }
    }

    pub(crate) fn can_switch_tabs(&self) -> bool {
        match self.active_tab {
            SetupTab::Harnesses => {
                self.connect.form.is_none()
                    && self.connect.pending_consent.is_none()
                    && self.connect.pending_delete.is_none()
                    && self.connect.login.is_none()
                    && !self.connect.filtering
            }
            SetupTab::Tiers => {
                self.tiers.dropdown.is_none()
                    && !self.tiers.edits_note()
                    && self.tiers.pending_remove.is_none()
            }
        }
    }
}

#[derive(Clone)]
pub(crate) enum Overlay {
    Help {
        scroll: usize,
    },
    Setup(Box<SetupOverlay>),
    ModelPicker(Box<ModelPickerState>),
    ModePicker {
        modes: Vec<SessionConfigChoice>,
        selected: usize,
        scroll: usize,
    },
    Sessions {
        sessions: Vec<LocalSessionSummary>,
        selected: usize,
        scroll: usize,
        query: TextInput,
        pending_delete: Option<(Uuid, String)>,
    },
    Bridge(Box<BridgeOverlay>),
    Form(FormState),
    WorkerInspector {
        worker: WorkerKey,
        scroll: usize,
        focused: Option<FocusedTranscriptItem>,
    },
    SideQuestion(SideQuestionView),
    Board(BoardView),
    Research(Box<ResearchView>),
    Tree(Box<TreeView>),
}

impl Overlay {
    pub(crate) fn worker_inspector(worker: WorkerKey) -> Self {
        Self::WorkerInspector {
            worker,
            scroll: 0,
            focused: None,
        }
    }

    pub(crate) fn board(name: String) -> Self {
        Self::Board(BoardView::new(name))
    }

    pub(crate) fn sessions(sessions: Vec<LocalSessionSummary>, open_session: Option<Uuid>) -> Self {
        Self::Sessions {
            selected: suggested_session_row(&sessions, "", open_session),
            sessions,
            scroll: 0,
            query: TextInput::default(),
            pending_delete: None,
        }
    }
}
