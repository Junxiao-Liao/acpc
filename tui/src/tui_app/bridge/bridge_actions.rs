use std::path::Path;

use acpc_core::{LocalEventStore, LocalSettings};
use tokio::sync::mpsc;

use rust_i18n::t;

use crate::remote_bridge::LiveBridge;
use crate::remote_host::validate_origin;
use crate::strings::bridge;
use crate::tui_app::bridge::open_bridge;
use crate::tui_app::connect_actions::spawn_connect_current;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::{ActiveSession, SessionBgResult};
use crate::tui_app::state::{ToastKind, TuiState};

pub(crate) async fn open_bridge_overlay(
    store: &LocalEventStore,
    bridge_config: &Option<(String, String)>,
    state: &mut TuiState,
) {
    let (settings, error) = match load_bridge_settings(store).await {
        Ok(settings) => (settings, String::new()),
        Err(message) => (LocalSettings::default(), message),
    };
    let has_saved_token =
        store.load_bridge_token().await.ok().flatten().is_some() || bridge_config.is_some();
    let active_origin = bridge_config
        .as_ref()
        .map(|(host, _)| host.clone())
        .or(settings.bridge_origin.clone());
    let mut overlay = crate::tui_app::overlay_state::BridgeOverlay {
        origin: Default::default(),
        token: Default::default(),
        focused: 0,
        enabled: settings.bridge_enabled,
        connected: state.notifications.bridge_active,
        has_saved_token,
        error,
    };
    if let Some(origin) = active_origin {
        overlay.origin.set_value(origin);
    }
    if has_saved_token {
        overlay
            .token
            .set_value(crate::tui_app::overlay_state::BRIDGE_TOKEN_MASK.to_owned());
    }
    state.overlay.overlay = Some(Overlay::Bridge(overlay));
}

pub(crate) struct EnableBridgeContext<'a> {
    pub active: &'a Option<ActiveSession>,
    pub store: &'a LocalEventStore,
    pub local_cwd: &'a Path,
    pub bridge: &'a mut Option<LiveBridge>,
    pub bridge_config: &'a mut Option<(String, String)>,
    pub sess_tx: &'a mpsc::UnboundedSender<SessionBgResult>,
    pub state: &'a mut TuiState,
}

pub(crate) async fn enable_bridge(
    origin: String,
    token: Option<String>,
    ctx: EnableBridgeContext<'_>,
) {
    let origin = match validate_origin(&origin) {
        Ok(origin) => origin,
        Err(error) => {
            ctx.state.set_toast(error.to_string(), ToastKind::Error);
            return;
        }
    };
    let Some(token) = resolve_bridge_token(token, ctx.bridge_config.as_ref(), ctx.store).await
    else {
        ctx.state
            .set_toast(t!(bridge::TOKEN_MISSING).into_owned(), ToastKind::Error);
        return;
    };
    if let Err(message) = save_enabled_bridge(ctx.store, &origin, &token).await {
        ctx.state.set_toast(message, ToastKind::Error);
        return;
    }
    *ctx.bridge_config = Some((origin.clone(), token.clone()));
    match ctx.active.as_ref() {
        Some(live) => reopen_bridge(live, origin, token, ctx).await,
        None => connect_session_for_bridge(ctx),
    }
}

async fn resolve_bridge_token(
    entered: Option<String>,
    bridge_config: Option<&(String, String)>,
    store: &LocalEventStore,
) -> Option<String> {
    if let Some(token) = entered.filter(|token| !token.is_empty()) {
        return Some(token);
    }
    match bridge_config {
        Some((_, saved)) => Some(saved.clone()),
        None => store.load_bridge_token().await.ok().flatten(),
    }
}

async fn save_enabled_bridge(
    store: &LocalEventStore,
    origin: &str,
    token: &str,
) -> Result<(), String> {
    change_bridge_settings(store, |settings| {
        settings.bridge_origin = Some(origin.to_owned());
        settings.bridge_enabled = true;
    })
    .await?;
    store
        .save_bridge_token(token)
        .await
        .map_err(|error| t!(bridge::TOKEN_SAVE_FAILED, error = error).into_owned())
}

async fn reopen_bridge(
    live: &ActiveSession,
    origin: String,
    token: String,
    ctx: EnableBridgeContext<'_>,
) {
    if let Some(old) = ctx.bridge.take() {
        old.cancel.cancel();
    }
    let opened = open_bridge(
        live,
        ctx.store,
        ctx.local_cwd,
        &ctx.state.session.harness,
        origin,
        token,
    )
    .await;
    ctx.state.notifications.bridge_active = opened.is_ok();
    match opened {
        Ok(opened) => {
            *ctx.bridge = Some(opened);
            ctx.state
                .set_toast(t!(bridge::CONNECTED_TOAST).into_owned(), ToastKind::Success);
        }
        Err(error) => ctx.state.set_toast(
            t!(bridge::CONNECT_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}

fn connect_session_for_bridge(ctx: EnableBridgeContext<'_>) {
    let EnableBridgeContext {
        store,
        local_cwd,
        sess_tx,
        state,
        ..
    } = ctx;
    state.notifications.bridge_active = false;
    if spawn_connect_current(store, local_cwd, state, sess_tx, None) {
        state.set_toast(
            t!(bridge::ENABLED_CONNECTING).into_owned(),
            ToastKind::Success,
        );
    } else {
        state.set_toast(t!(bridge::ENABLED_DEFERRED).into_owned(), ToastKind::Info);
    }
}

pub(crate) async fn disable_bridge(
    store: &LocalEventStore,
    bridge_config: &mut Option<(String, String)>,
    bridge: &mut Option<LiveBridge>,
    state: &mut TuiState,
) {
    detach_bridge(bridge_config, bridge, state);
    let saved = change_bridge_settings(store, |settings| settings.bridge_enabled = false).await;
    match saved {
        Ok(()) => state.set_toast(t!(bridge::DISABLED_TOAST).into_owned(), ToastKind::Info),
        Err(message) => state.set_toast(message, ToastKind::Error),
    }
}

pub(crate) async fn clear_bridge(
    store: &LocalEventStore,
    bridge_config: &mut Option<(String, String)>,
    bridge: &mut Option<LiveBridge>,
    state: &mut TuiState,
) {
    detach_bridge(bridge_config, bridge, state);
    let token_deleted = store
        .clear_bridge_token()
        .await
        .map_err(|error| t!(bridge::TOKEN_DELETE_FAILED, error = error).into_owned());
    let settings_saved = change_bridge_settings(store, |settings| {
        settings.bridge_enabled = false;
        settings.bridge_origin = None;
    })
    .await;
    match token_deleted.and(settings_saved) {
        Ok(()) => state.set_toast(
            t!(bridge::CREDENTIALS_CLEARED).into_owned(),
            ToastKind::Info,
        ),
        Err(message) => state.set_toast(message, ToastKind::Error),
    }
}

fn detach_bridge(
    bridge_config: &mut Option<(String, String)>,
    bridge: &mut Option<LiveBridge>,
    state: &mut TuiState,
) {
    *bridge_config = None;
    if let Some(old) = bridge.take() {
        old.cancel.cancel();
    }
    state.notifications.bridge_active = false;
}

async fn load_bridge_settings(store: &LocalEventStore) -> Result<LocalSettings, String> {
    store
        .load_settings()
        .await
        .map_err(|error| t!(bridge::SETTINGS_LOAD_FAILED, error = error).into_owned())
}

async fn change_bridge_settings(
    store: &LocalEventStore,
    change: impl FnOnce(&mut LocalSettings),
) -> Result<(), String> {
    let mut settings = load_bridge_settings(store).await?;
    change(&mut settings);
    store
        .save_settings(&settings)
        .await
        .map_err(|error| t!(bridge::SETTINGS_SAVE_FAILED, error = error).into_owned())
}
