use std::collections::HashMap;

use uuid::Uuid;

use crate::local_events::branch::BranchPoint;

pub(super) struct PromptMark {
    pub seq: i64,
    pub turn_id: Option<Uuid>,
    pub text: String,
}

pub(super) struct SessionOutline {
    pub session: Uuid,
    pub parent: Option<(Uuid, i64)>,
    pub head: i64,
    pub last_activity_ms: i64,
    pub prompts: Vec<PromptMark>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartPosition {
    pub part: usize,
    pub after_seq: i64,
}

#[derive(Clone, Debug)]
pub struct TreePart {
    pub owner: Uuid,
    pub first_seq: i64,
    pub last_seq: i64,
    pub prompt: String,
    pub parent: Option<PartPosition>,
}

#[derive(Clone, Debug)]
pub struct BranchEnd {
    pub session: Uuid,
    pub at: PartPosition,
    pub last_activity_ms: i64,
}

#[derive(Clone, Debug, Default)]
pub struct ConversationTree {
    pub parts: Vec<TreePart>,
    pub ends: Vec<BranchEnd>,
    pub shown: Option<PartPosition>,
}

type PartKey = (Option<usize>, Option<Uuid>, String);

struct SessionPath {
    session: Uuid,
    parts: Vec<(i64, usize)>,
    copied_up_to: Option<PartPosition>,
}

impl SessionPath {
    fn position_at(&self, seq: i64, parts: &[TreePart]) -> Option<PartPosition> {
        let index = self
            .parts
            .partition_point(|(first_seq, _)| *first_seq <= seq)
            .checked_sub(1)?;
        let &(_, part) = self.parts.get(index)?;
        let shown = parts.get(part)?;
        let after_seq = if shown.owner == self.session {
            seq.min(shown.last_seq)
        } else {
            self.copied_up_to
                .filter(|copied| copied.part == part)
                .map_or(shown.last_seq, |copied| copied.after_seq)
        };
        Some(PartPosition { part, after_seq })
    }
}

pub(super) fn merge_outlines(
    outlines: Vec<SessionOutline>,
    shown: BranchPoint,
) -> ConversationTree {
    let mut tree = ConversationTree::default();
    let mut known: HashMap<PartKey, usize> = HashMap::new();
    let mut paths: HashMap<Uuid, SessionPath> = HashMap::new();
    for outline in outlines {
        let copied_up_to = outline
            .parent
            .and_then(|(parent, fork_seq)| paths.get(&parent)?.position_at(fork_seq, &tree.parts));
        let mut path = SessionPath {
            session: outline.session,
            parts: Vec::new(),
            copied_up_to,
        };
        let next_prompts = outline.prompts.iter().skip(1).map(|next| next.seq - 1);
        let ends: Vec<i64> = next_prompts.chain([outline.head]).collect();
        for (prompt, last_seq) in outline.prompts.into_iter().zip(ends) {
            let previous = path.parts.last().map(|(_, part)| *part);
            let key = (previous, prompt.turn_id, prompt.text.clone());
            let part = *known.entry(key).or_insert_with(|| {
                tree.parts.push(TreePart {
                    owner: outline.session,
                    first_seq: prompt.seq,
                    last_seq,
                    prompt: prompt.text,
                    parent: path.position_at(prompt.seq - 1, &tree.parts),
                });
                tree.parts.len() - 1
            });
            path.parts.push((prompt.seq, part));
        }
        if let Some(at) = path.position_at(i64::MAX, &tree.parts) {
            tree.ends.push(BranchEnd {
                session: outline.session,
                at,
                last_activity_ms: outline.last_activity_ms,
            });
        }
        paths.insert(outline.session, path);
    }
    tree.shown = paths
        .get(&shown.session)
        .and_then(|path| path.position_at(shown.up_to_seq, &tree.parts));
    tree
}
