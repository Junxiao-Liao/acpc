use ratatui::layout::Rect;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HitTarget {
    Composer,
    SlashItem(usize),
    ApprovalChoice(usize),
    StatusFusion,
    StatusHarnesses,
    StatusModel,
    StatusMode,
    StatusWorkers,
    StatusHelp,
    StatusConnect,
    StatusForm,
    StatusScrollBottom,
    WelcomeAction(&'static str),
    CopyCodeBlock(usize),
    TranscriptFold(usize),
    WorkerInspector(String),
    TreeRow(usize),
    ToastDismiss,
    SetupStep(usize),
    SetupStartSession,
    SetupAddCustom,
    SetupSyncRegistry,
    SetupFilterInput,
    SetupConfiguredRow(usize),
    SetupRegistryRow(usize),
    SetupConsentConfirm,
    SetupConsentCancel,
    FormField(usize),
    FormTab(usize),
    FormOption(usize),
    FormNote,
    FormSubmit,
    FormDecline,
    FormCancel,
    FormToggleAdvanced,
    FormProbeButton,
    FormSaveButton,
    FormCancelButton,
    TierCard(usize),
    FusionRow(usize),
    TierDropdownOption(usize),
    FusionAction(&'static str),
    ModelSetupRow(usize),
    ModelSetupProbe(usize),
    PickerSearchInput,
    PickerRow(usize),
    PickerAction(&'static str),
    BridgeField(usize),
    BridgeSubmit,
    ResearchDepth,
    ResearchTopic,
    NewSession,
    CloseOverlay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollZone {
    Transcript,
    Workers,
    SetupLeft,
    SetupRight,
    SetupModels,
    OverlayList,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DividerId {
    MainWorkers,
    SetupSplit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollbarMetrics {
    pub track_rect: Rect,
    pub thumb_top: u16,
    pub thumb_height: u16,
    pub max_offset: usize,
    pub viewport_items: usize,
    pub offset: usize,
}

impl ScrollbarMetrics {
    pub fn contains(&self, col: u16, row: u16) -> bool {
        col >= self.track_rect.x
            && col < self.track_rect.x.saturating_add(self.track_rect.width)
            && row >= self.track_rect.y
            && row < self.track_rect.y.saturating_add(self.track_rect.height)
    }

    pub fn is_on_thumb(&self, row: u16) -> bool {
        row >= self.thumb_top && row < self.thumb_top.saturating_add(self.thumb_height)
    }

    pub fn offset_for_row(&self, row: u16, grab_offset: u16) -> usize {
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

    pub fn page_offset_for_track_click(&self, row: u16) -> usize {
        let next = if row < self.thumb_top {
            self.offset.saturating_sub(self.viewport_items.max(1))
        } else {
            self.offset.saturating_add(self.viewport_items.max(1))
        };
        next.min(self.max_offset)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DividerMetrics {
    pub id: DividerId,
    pub rect: Rect,
    pub container: Rect,
}

#[derive(Clone, Debug, Default)]
pub struct HitMap {
    targets: Vec<(Rect, HitTarget)>,
    scroll_zones: Vec<(Rect, ScrollZone)>,
    scrollbars: Vec<(ScrollZone, ScrollbarMetrics)>,
    dividers: Vec<DividerMetrics>,
}

impl HitMap {
    pub fn push_target(&mut self, rect: Rect, target: HitTarget) {
        if rect.width > 0 && rect.height > 0 {
            self.targets.push((rect, target));
        }
    }

    pub fn push_scroll_zone(&mut self, rect: Rect, zone: ScrollZone) {
        if rect.width > 0 && rect.height > 0 {
            self.scroll_zones.push((rect, zone));
        }
    }

    pub fn push_scrollbar(&mut self, zone: ScrollZone, metrics: ScrollbarMetrics) {
        if metrics.track_rect.width > 0 && metrics.track_rect.height > 0 {
            self.scrollbars.push((zone, metrics));
        }
    }

    pub fn push_divider(&mut self, metrics: DividerMetrics) {
        if metrics.rect.width > 0 && metrics.rect.height > 0 {
            self.dividers.push(metrics);
        }
    }

    pub fn mask_rect(&mut self, rect: Rect) {
        self.targets.retain(|(item, _)| !rects_overlap(*item, rect));
        self.scroll_zones
            .retain(|(item, _)| !rects_overlap(*item, rect));
        self.scrollbars
            .retain(|(_, item)| !rects_overlap(item.track_rect, rect));
        self.dividers.retain(|item| !rects_overlap(item.rect, rect));
    }

    pub fn hit_test(&self, col: u16, row: u16) -> Option<&HitTarget> {
        self.targets
            .iter()
            .rev()
            .find(|(rect, _)| rect_contains(*rect, col, row))
            .map(|(_, target)| target)
    }

    pub fn rect_for_target(&self, target: &HitTarget) -> Option<Rect> {
        self.targets
            .iter()
            .rev()
            .find(|(_, candidate)| candidate == target)
            .map(|(rect, _)| *rect)
    }

    pub fn scroll_zone_at(&self, col: u16, row: u16) -> Option<ScrollZone> {
        self.scroll_zones
            .iter()
            .rev()
            .find(|(rect, _)| rect_contains(*rect, col, row))
            .map(|(_, zone)| *zone)
    }

    pub fn overlay_selection_at(&self, col: u16, row: u16) -> Option<Rect> {
        self.scroll_zones
            .iter()
            .rev()
            .find(|(rect, zone)| {
                !matches!(zone, ScrollZone::Transcript | ScrollZone::Workers)
                    && rect_contains(*rect, col, row)
            })
            .map(|(rect, _)| *rect)
    }

    pub fn scrollbar_at(&self, col: u16, row: u16) -> Option<(ScrollZone, ScrollbarMetrics)> {
        self.scrollbars
            .iter()
            .rev()
            .find(|(_, metrics)| metrics.contains(col, row))
            .copied()
    }

    pub fn scrollbar_for_zone(&self, zone: ScrollZone) -> Option<ScrollbarMetrics> {
        self.scrollbars
            .iter()
            .rev()
            .find(|(candidate, _)| *candidate == zone)
            .map(|(_, metrics)| *metrics)
    }

    pub fn divider_at(&self, col: u16, row: u16) -> Option<DividerMetrics> {
        self.dividers
            .iter()
            .rev()
            .find(|item| rect_contains(item.rect, col, row))
            .copied()
    }

    pub fn divider_by_id(&self, id: DividerId) -> Option<DividerMetrics> {
        self.dividers
            .iter()
            .rev()
            .find(|item| item.id == id)
            .copied()
    }
}

pub fn rect_contains(rect: Rect, col: u16, row: u16) -> bool {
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
