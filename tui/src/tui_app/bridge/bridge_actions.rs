use std::path::Path;

use acpc_core::{LocalEventStore, LocalSettings};
use tokio::sync::mpsc;

use rust_i18n::t;

use crate::remote_bridge::LiveBridge;
use crate::strings::bridge;
use crate::tui_app::bridge::open_bridge;
use crate::tui_app::bridge_overlay::{BridgeOverlay, NewSignIn, SavedSignIn, session_link};
use crate::tui_app::clipboard::copy_with_notice;
use crate::tui_app::connect_actions::spawn_connect_current;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::session_ops::{ActiveSession, SessionBgResult};
use crate::tui_app::state::{ToastKind, TuiState};

pub(crate) async fn open_bridge_overlay(
    store: &LocalEventStore,
    bridge_config: Option<&(String, String)>,
    state: &mut TuiState,
) {
    let (settings, error) = match load_bridge_settings(store).await {
        Ok(settings) => (settings, String::new()),
        Err(message) => (LocalSettings::default(), message),
    };
    let has_token =
        bridge_config.is_some() || store.load_bridge_token().await.ok().flatten().is_some();
    let saved = SavedSignIn {
        origin: bridge_config
            .map(|(origin, _)| origin.clone())
            .or(settings.bridge_origin),
        name: settings.bridge_account,
        enabled: settings.bridge_enabled || bridge_config.is_some(),
        has_token,
    };
    show_bridge_overlay(state, saved, error);
}

fn show_bridge_overlay(state: &mut TuiState, saved: SavedSignIn, error: String) {
    let overlay = BridgeOverlay::new(saved, state.notifications.bridge.clone(), error);
    state.overlay.overlay = Some(Overlay::Bridge(Box::new(overlay)));
}

pub(crate) fn copy_bridge_link(bridge_config: Option<&(String, String)>, state: &mut TuiState) {
    if let Some(((origin, _), session)) = bridge_config.zip(state.session.logical_session_id) {
        let link = session_link(origin, session);
        copy_with_notice(state, Some(bridge::THE_LINK), &link);
    }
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
    new_sign_in: Option<NewSignIn>,
    ctx: EnableBridgeContext<'_>,
) {
    let sign_in = match new_sign_in {
        Some(new_sign_in) => Some(new_sign_in),
        None => saved_sign_in(ctx.bridge_config.as_ref(), ctx.store).await,
    };
    let Some(NewSignIn { token, name }) = sign_in else {
        ctx.state
            .set_toast(t!(bridge::TOKEN_MISSING).into_owned(), ToastKind::Error);
        return;
    };
    if let Err(message) = save_enabled_bridge(ctx.store, &origin, name.clone(), &token).await {
        if let Some(Overlay::Bridge(ov)) = ctx.state.overlay.overlay.as_mut() {
            ov.error = message;
        }
        return;
    }
    *ctx.bridge_config = Some((origin.clone(), token.clone()));
    let saved = SavedSignIn {
        origin: Some(origin.clone()),
        name,
        enabled: true,
        has_token: true,
    };
    show_bridge_overlay(ctx.state, saved, String::new());
    match ctx.active.as_ref() {
        Some(live) => reopen_bridge(live, origin, token, ctx).await,
        None => {
            spawn_connect_current(ctx.store, ctx.local_cwd, ctx.state, ctx.sess_tx);
        }
    }
}

async fn saved_sign_in(
    bridge_config: Option<&(String, String)>,
    store: &LocalEventStore,
) -> Option<NewSignIn> {
    let token = match bridge_config {
        Some((_, saved)) => Some(saved.clone()),
        None => store.load_bridge_token().await.ok().flatten(),
    }?;
    let settings = load_bridge_settings(store).await.unwrap_or_default();
    Some(NewSignIn {
        token,
        name: settings.bridge_account,
    })
}

async fn save_enabled_bridge(
    store: &LocalEventStore,
    origin: &str,
    name: Option<String>,
    token: &str,
) -> Result<(), String> {
    let origin = origin.to_owned();
    change_bridge_settings(store, |settings| {
        settings.bridge_origin = Some(origin);
        settings.bridge_account = name;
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
    match opened {
        Ok(opened) => *ctx.bridge = Some(opened),
        Err(error) => ctx.state.set_toast(
            t!(bridge::CONNECT_FAILED, error = error).into_owned(),
            ToastKind::Error,
        ),
    }
}

pub(crate) async fn disable_bridge(
    store: &LocalEventStore,
    bridge_config: &mut Option<(String, String)>,
    bridge: &mut Option<LiveBridge>,
    state: &mut TuiState,
) {
    detach_bridge(bridge_config, bridge);
    let saved = change_bridge_settings(store, |settings| settings.bridge_enabled = false).await;
    match saved {
        Ok(()) => state.set_toast(t!(bridge::DISCONNECTED).into_owned(), ToastKind::Info),
        Err(message) => state.set_toast(message, ToastKind::Error),
    }
}

pub(crate) async fn clear_bridge(
    store: &LocalEventStore,
    bridge_config: &mut Option<(String, String)>,
    bridge: &mut Option<LiveBridge>,
    state: &mut TuiState,
) {
    detach_bridge(bridge_config, bridge);
    let token_deleted = store
        .clear_bridge_token()
        .await
        .map_err(|error| t!(bridge::TOKEN_DELETE_FAILED, error = error).into_owned());
    let settings_saved = change_bridge_settings(store, |settings| {
        settings.bridge_enabled = false;
        settings.bridge_origin = None;
        settings.bridge_account = None;
    })
    .await;
    match token_deleted.and(settings_saved) {
        Ok(()) => state.set_toast(t!(bridge::FORGOTTEN).into_owned(), ToastKind::Info),
        Err(message) => state.set_toast(message, ToastKind::Error),
    }
}

fn detach_bridge(bridge_config: &mut Option<(String, String)>, bridge: &mut Option<LiveBridge>) {
    *bridge_config = None;
    if let Some(old) = bridge.take() {
        old.cancel.cancel();
    }
}

async fn load_bridge_settings(store: &LocalEventStore) -> Result<LocalSettings, String> {
    store
        .load_settings()
        .await
        .map_err(|error| t!(bridge::SETTINGS_LOAD_FAILED, error = error).into_owned())
}

async fn change_bridge_settings(
    store: &LocalEventStore,
    change: impl FnOnce(&mut LocalSettings) + Send + 'static,
) -> Result<(), String> {
    load_bridge_settings(store).await?;
    store
        .update_settings(|settings| {
            change(settings);
            Ok(())
        })
        .await
        .map(|_| ())
        .map_err(|error| t!(bridge::SETTINGS_SAVE_FAILED, error = error).into_owned())
}
