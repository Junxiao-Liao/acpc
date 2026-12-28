use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use acpc_core::Session;
use acpc_core::approvals::DecisionBroker;
use acpc_core::orchestration::AnswerCollector;
use acpc_core::turn_queue::TurnOutcome;
use serde_json::Value;
use tokio::time::MissedTickBehavior;

use super::activities::Activities;
use super::stop::{StopReason, TurnStop};

const LONGEST_ANSWER_BYTES: usize = 16 * 1024 * 1024;
const MOST_MESSAGES: usize = 16 * 1024;
const TIME_BETWEEN_PREVIEWS: Duration = Duration::from_millis(100);
const LONGEST_SILENCE: Duration = Duration::from_secs(30 * 60);

pub(crate) struct Reply {
    pub text: String,
    pub activities: Vec<Value>,
    pub outcome: anyhow::Result<TurnOutcome>,
    pub notices: Option<String>,
}

struct Progress {
    answer: AnswerCollector,
    activities: Activities,
    is_shown: bool,
    last_update: Instant,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            answer: AnswerCollector::with_room_for(LONGEST_ANSWER_BYTES, MOST_MESSAGES),
            activities: Activities::default(),
            is_shown: true,
            last_update: Instant::now(),
        }
    }
}

impl Progress {
    fn take_in(&mut self, update: &Value) -> anyhow::Result<()> {
        if update["sessionUpdate"] != "notice" {
            self.last_update = Instant::now();
        }
        self.is_shown = false;
        self.activities.take_in(update)?;
        self.answer.push(update);
        Ok(())
    }

    fn show(&mut self, show_text: impl FnOnce(&str)) {
        if !std::mem::replace(&mut self.is_shown, true) {
            self.answer.with_text(show_text);
        }
    }

    fn is_silent(&self) -> bool {
        self.last_update.elapsed() > LONGEST_SILENCE && !self.activities.is_any_call_open()
    }
}

fn lock(progress: &Mutex<Progress>) -> MutexGuard<'_, Progress> {
    progress
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) async fn run_prompt(
    session: &mut Session,
    prompt: &str,
    broker: Option<&DecisionBroker>,
    stop: &TurnStop,
    show_text: impl Fn(&str) + Send,
) -> Reply {
    let progress = Arc::new(Mutex::new(Progress::default()));
    let collected = Arc::clone(&progress);
    let collect = async move |update: Value| lock(&collected).take_in(&update);
    let mut response: Pin<Box<dyn Future<Output = anyhow::Result<TurnOutcome>> + Send + '_>> =
        Box::pin(session.prompt_controlled(prompt, broker, stop.token(), collect));
    let mut previews = tokio::time::interval(TIME_BETWEEN_PREVIEWS);
    previews.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let outcome = loop {
        tokio::select! {
            outcome = &mut response => break outcome,
            _ = previews.tick() => {
                let mut progress = lock(&progress);
                progress.show(&show_text);
                if progress.is_silent() {
                    stop.request(StopReason::Silence);
                }
            }
        }
    };
    let Progress {
        answer, activities, ..
    } = std::mem::take(&mut *lock(&progress));
    Reply {
        notices: answer.failure_context(),
        text: answer.into_text(),
        activities: activities.into_updates(),
        outcome,
    }
}
