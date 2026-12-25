use ratatui::layout::Rect;
use uuid::Uuid;

use crate::tui_app::research_view::ResearchPane;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HitTarget {
    Composer,
    SlashItem(usize),
    FileCompletion(usize),
    ApprovalChoice(usize),
    StatusFusion,
    StatusHarnesses,
    StatusModel,
    StatusMode,
    StatusWorkers,
    StatusHelp,
    StatusForm,
    StatusScrollBottom,
    WelcomeAction(&'static str),
    CopyCodeBlock(usize),
    TranscriptFold(usize),
    StreamingThought(String),
    ToolCard(String),
    WorkerInspector(String),
    Research(Uuid),
    ResearchPane(ResearchPane),
    ResearchSource(usize),
    TreeRow(usize),
    ToastDismiss,
    ConnectAddCustom,
    ConnectSyncRegistry,
    ConnectFilterInput,
    ConnectConfiguredRow(usize),
    ConnectRegistryRow(usize),
    ConnectConsentConfirm,
    ConnectConsentCancel,
    FormField(usize),
    FormTab(usize),
    FormOption(usize),
    FormNote,
    FormSubmit,
    FormDecline,
    FormCancel,
    FormHide,
    FormToggleAdvanced,
    FormProbeButton,
    FormSaveButton,
    FormCancelButton,
    TiersRow(crate::tui_app::tiers_state::TiersRow),
    TiersStep(crate::tui_app::tiers_state::TiersRow, isize),
    TiersDropdownOption(usize),
    PickerSearchInput,
    PickerRow(usize),
    PickerAction(&'static str),
    BridgeField(usize),
    BridgeSubmit,
    BridgeSecondary,
    CloseOverlay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScrollZone {
    Transcript,
    Approval,
    Form,
    Workers,
    ConnectLeft,
    ConnectRight,
    Tiers,
    OverlayList,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DividerId {
    MainWorkers,
    ConnectSplit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScrollbarMetrics {
    pub track_rect: Rect,
    pub thumb_top: u16,
    pub thumb_height: u16,
    pub max_offset: usize,
    pub viewport_items: usize,
    pub offset: usize,
}

impl ScrollbarMetrics {
    pub(crate) fn contains(&self, col: u16, row: u16) -> bool {
        col >= self.track_rect.x
            && col < self.track_rect.x.saturating_add(self.track_rect.width)
            && row >= self.track_rect.y
            && row < self.track_rect.y.saturating_add(self.track_rect.height)
    }

    pub(crate) fn is_on_thumb(&self, row: u16) -> bool {
        row >= self.thumb_top && row < self.thumb_top.saturating_add(self.thumb_height)
    }

    pub(crate) fn offset_for_row(&self, row: u16, grab_offset: u16) -> usize {
        let travel = self.track_rect.height.saturating_sub(self.thumb_height);
        if travel == 0 {
            return 0;
        }
        let desired = row
            .saturating_sub(self.track_rect.y)
            .saturating_sub(grab_offset)
            .min(travel);
        ((desired as u128 * self.max_offset as u128) / travel as u128) as usize
    }

    pub(crate) fn page_offset_for_track_click(&self, row: u16) -> usize {
        let next = if row < self.thumb_top {
            self.offset.saturating_sub(self.viewport_items.max(1))
        } else {
            self.offset.saturating_add(self.viewport_items.max(1))
        };
        next.min(self.max_offset)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DividerMetrics {
    pub id: DividerId,
    pub rect: Rect,
    pub container: Rect,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct HitMap {
    targets: Vec<(Rect, HitTarget)>,
    scroll_zones: Vec<(Rect, ScrollZone)>,
    scrollbars: Vec<(ScrollZone, ScrollbarMetrics)>,
    dividers: Vec<DividerMetrics>,
}

impl HitMap {
    pub(crate) fn push_target(&mut self, rect: Rect, target: HitTarget) {
        if rect.width > 0 && rect.height > 0 {
            self.targets.push((rect, target));
        }
    }

    pub(crate) fn push_scroll_zone(&mut self, rect: Rect, zone: ScrollZone) {
        if rect.width > 0 && rect.height > 0 {
            self.scroll_zones.push((rect, zone));
        }
    }

    pub(crate) fn push_scrollbar(&mut self, zone: ScrollZone, metrics: ScrollbarMetrics) {
        if metrics.track_rect.width > 0 && metrics.track_rect.height > 0 {
            self.scrollbars.push((zone, metrics));
        }
    }

    pub(crate) fn push_divider(&mut self, metrics: DividerMetrics) {
        if metrics.rect.width > 0 && metrics.rect.height > 0 {
            self.dividers.push(metrics);
        }
    }

    pub(crate) fn mask_rect(&mut self, rect: Rect) {
        self.targets.retain(|(item, _)| !rects_overlap(*item, rect));
        self.scroll_zones
            .retain(|(item, _)| !rects_overlap(*item, rect));
        self.scrollbars
            .retain(|(_, item)| !rects_overlap(item.track_rect, rect));
        self.dividers.retain(|item| !rects_overlap(item.rect, rect));
    }

    pub(crate) fn hit_test(&self, col: u16, row: u16) -> Option<&HitTarget> {
        self.targets
            .iter()
            .rev()
            .find(|(rect, _)| rect_contains(*rect, col, row))
            .map(|(_, target)| target)
    }

    pub(crate) fn lowest_target<T>(&self, pick: impl Fn(&HitTarget) -> Option<T>) -> Option<T> {
        self.targets
            .iter()
            .rev()
            .find_map(|(_, target)| pick(target))
    }

    pub(crate) fn rect_for_target(&self, target: &HitTarget) -> Option<Rect> {
        self.targets
            .iter()
            .rev()
            .find(|(_, candidate)| candidate == target)
            .map(|(rect, _)| *rect)
    }

    pub(crate) fn scroll_zone_at(&self, col: u16, row: u16) -> Option<ScrollZone> {
        self.scroll_zones
            .iter()
            .rev()
            .find(|(rect, _)| rect_contains(*rect, col, row))
            .map(|(_, zone)| *zone)
    }

    pub(crate) fn overlay_selection_at(&self, col: u16, row: u16) -> Option<Rect> {
        self.scroll_zones
            .iter()
            .rev()
            .find(|(rect, zone)| {
                !matches!(zone, ScrollZone::Transcript | ScrollZone::Workers)
                    && rect_contains(*rect, col, row)
            })
            .map(|(rect, _)| *rect)
    }

    pub(crate) fn scrollbar_at(
        &self,
        col: u16,
        row: u16,
    ) -> Option<(ScrollZone, ScrollbarMetrics)> {
        self.scrollbars
            .iter()
            .rev()
            .find(|(_, metrics)| metrics.contains(col, row))
            .copied()
    }

    pub(crate) fn scrollbar_for_zone(&self, zone: ScrollZone) -> Option<ScrollbarMetrics> {
        self.scrollbars
            .iter()
            .rev()
            .find(|(candidate, _)| *candidate == zone)
            .map(|(_, metrics)| *metrics)
    }

    pub(crate) fn divider_at(&self, col: u16, row: u16) -> Option<DividerMetrics> {
        self.dividers
            .iter()
            .rev()
            .find(|item| rect_contains(item.rect, col, row))
            .copied()
    }

    pub(crate) fn divider_by_id(&self, id: DividerId) -> Option<DividerMetrics> {
        self.dividers
            .iter()
            .rev()
            .find(|item| item.id == id)
            .copied()
    }
}

pub(crate) fn rect_contains(rect: Rect, col: u16, row: u16) -> bool {
    col >= rect.x
        && col < rect.x.saturating_add(rect.width)
        && row >= rect.y
        && row < rect.y.saturating_add(rect.height)
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x.saturating_add(b.width)
        && b.x < a.x.saturating_add(a.width)
        && a.y < b.y.saturating_add(b.height)
        && b.y < a.y.saturating_add(a.height)
}
