use std::borrow::Cow;

use rust_i18n::t;
use uuid::Uuid;

use crate::remote_bridge::BridgeStatus;
use crate::strings::bridge;
use crate::tui_app::text_input::TextInput;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BridgeField {
    WebAddress,
    Name,
    Password,
    Token,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BridgeButton {
    SignIn,
    UseToken,
    UsePassword,
    Connect,
    ChangeSignIn,
    CopyLink,
    Disconnect,
    Forget,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BridgeSlot {
    Field(BridgeField),
    Button(BridgeButton),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BridgeView {
    SavedSignIn,
    PasswordForm,
    TokenForm,
}

pub(crate) struct SignInRequest {
    pub id: Uuid,
    pub origin: String,
    pub name: String,
    pub password: String,
}

pub(crate) struct NewSignIn {
    pub token: String,
    pub name: Option<String>,
}

pub(crate) struct SavedSignIn {
    pub origin: Option<String>,
    pub name: Option<String>,
    pub enabled: bool,
    pub has_token: bool,
}

#[derive(Clone)]
pub(crate) struct BridgeOverlay {
    pub view: BridgeView,
    pub web_address: TextInput,
    pub name: TextInput,
    pub password: TextInput,
    pub token: TextInput,
    pub focused: usize,
    pub enabled: bool,
    pub status: Option<BridgeStatus>,
    pub waits_for: Option<Uuid>,
    pub error: String,
    pub has_saved_sign_in: bool,
    pub pending_forget: bool,
    saved_origin: Option<String>,
    saved_name: Option<String>,
}

fn filled(text: Option<String>) -> TextInput {
    let mut input = TextInput::default();
    input.set_value(text.unwrap_or_default());
    input
}

impl BridgeOverlay {
    pub(crate) fn new(saved: SavedSignIn, status: Option<BridgeStatus>, error: String) -> Self {
        let is_usable = saved.has_token && saved.origin.is_some();
        Self {
            view: if is_usable {
                BridgeView::SavedSignIn
            } else {
                BridgeView::PasswordForm
            },
            web_address: filled(saved.origin.clone()),
            name: filled(saved.name.clone()),
            password: TextInput::default(),
            token: TextInput::default(),
            focused: 0,
            enabled: saved.enabled && is_usable,
            status,
            waits_for: None,
            error,
            has_saved_sign_in: is_usable,
            pending_forget: false,
            saved_origin: saved.origin,
            saved_name: saved.name,
        }
    }

    pub(crate) fn show_form(&mut self, view: BridgeView) {
        self.view = view;
        self.waits_for = None;
        self.error.clear();
        self.pending_forget = false;
        self.focused = self
            .fields()
            .iter()
            .position(|field| self.input(*field).value().trim().is_empty())
            .unwrap_or_default();
    }

    pub(crate) fn show_saved(&mut self) {
        if !self.has_saved_sign_in {
            return;
        }
        self.view = BridgeView::SavedSignIn;
        self.waits_for = None;
        self.error.clear();
        self.pending_forget = false;
        self.web_address
            .set_value(self.saved_origin.clone().unwrap_or_default());
        self.name
            .set_value(self.saved_name.clone().unwrap_or_default());
        self.password.clear();
        self.token.clear();
        self.focused = 0;
    }

    pub(crate) fn fields(&self) -> &'static [BridgeField] {
        match self.view {
            BridgeView::SavedSignIn => &[],
            BridgeView::PasswordForm => &[
                BridgeField::WebAddress,
                BridgeField::Name,
                BridgeField::Password,
            ],
            BridgeView::TokenForm => &[BridgeField::WebAddress, BridgeField::Token],
        }
    }

    pub(crate) fn buttons(&self) -> &'static [BridgeButton] {
        match (
            self.view,
            self.has_saved_sign_in,
            self.enabled,
            &self.status,
        ) {
            (BridgeView::PasswordForm, true, ..) => &[
                BridgeButton::SignIn,
                BridgeButton::UseToken,
                BridgeButton::Back,
            ],
            (BridgeView::PasswordForm, false, ..) => {
                &[BridgeButton::SignIn, BridgeButton::UseToken]
            }
            (BridgeView::TokenForm, true, ..) => &[
                BridgeButton::Connect,
                BridgeButton::UsePassword,
                BridgeButton::Back,
            ],
            (BridgeView::TokenForm, false, ..) => {
                &[BridgeButton::Connect, BridgeButton::UsePassword]
            }
            (BridgeView::SavedSignIn, _, false, _) => &[
                BridgeButton::Connect,
                BridgeButton::ChangeSignIn,
                BridgeButton::Forget,
            ],
            (BridgeView::SavedSignIn, _, true, Some(BridgeStatus::Connected)) => &[
                BridgeButton::CopyLink,
                BridgeButton::Disconnect,
                BridgeButton::ChangeSignIn,
                BridgeButton::Forget,
            ],
            (BridgeView::SavedSignIn, _, true, Some(BridgeStatus::AuthFailed)) => &[
                BridgeButton::ChangeSignIn,
                BridgeButton::Disconnect,
                BridgeButton::Forget,
            ],
            (BridgeView::SavedSignIn, _, true, _) => &[
                BridgeButton::Connect,
                BridgeButton::Disconnect,
                BridgeButton::Forget,
            ],
        }
    }

    pub(crate) fn slots(&self) -> Vec<BridgeSlot> {
        let fields = self.fields().iter().copied().map(BridgeSlot::Field);
        let buttons = self.buttons().iter().copied().map(BridgeSlot::Button);
        fields.chain(buttons).collect()
    }

    pub(crate) fn focused_slot(&self) -> Option<BridgeSlot> {
        self.slots().get(self.focused).copied()
    }

    pub(crate) fn focus(&mut self, slot: BridgeSlot) {
        if let Some(index) = self.slots().iter().position(|shown| *shown == slot) {
            self.focused = index;
        }
    }

    pub(crate) fn input(&self, field: BridgeField) -> &TextInput {
        match field {
            BridgeField::WebAddress => &self.web_address,
            BridgeField::Name => &self.name,
            BridgeField::Password => &self.password,
            BridgeField::Token => &self.token,
        }
    }

    pub(crate) fn input_mut(&mut self, field: BridgeField) -> &mut TextInput {
        match field {
            BridgeField::WebAddress => &mut self.web_address,
            BridgeField::Name => &mut self.name,
            BridgeField::Password => &mut self.password,
            BridgeField::Token => &mut self.token,
        }
    }

    pub(crate) fn focused_input_mut(&mut self) -> Option<&mut TextInput> {
        match self.focused_slot()? {
            BridgeSlot::Field(field) => Some(self.input_mut(field)),
            BridgeSlot::Button(_) => None,
        }
    }

    pub(crate) fn button_label(&self, button: BridgeButton) -> Cow<'static, str> {
        match button {
            BridgeButton::SignIn if self.waits_for.is_some() => t!(bridge::BUTTON_SIGNING_IN),
            BridgeButton::SignIn => t!(bridge::BUTTON_SIGN_IN),
            BridgeButton::UseToken => t!(bridge::BUTTON_USE_TOKEN),
            BridgeButton::UsePassword => t!(bridge::BUTTON_USE_PASSWORD),
            BridgeButton::Connect if self.enabled => t!(bridge::BUTTON_RECONNECT),
            BridgeButton::Connect => t!(bridge::BUTTON_CONNECT),
            BridgeButton::ChangeSignIn
                if self.enabled && self.status == Some(BridgeStatus::AuthFailed) =>
            {
                t!(bridge::BUTTON_SIGN_IN_AGAIN)
            }
            BridgeButton::ChangeSignIn => t!(bridge::BUTTON_CHANGE_SIGN_IN),
            BridgeButton::CopyLink => t!(bridge::BUTTON_COPY_LINK),
            BridgeButton::Disconnect => t!(bridge::BUTTON_DISCONNECT),
            BridgeButton::Forget => t!(bridge::BUTTON_FORGET),
            BridgeButton::Back => t!(bridge::BUTTON_BACK),
        }
    }

    pub(crate) fn takes_answer(&mut self, id: Uuid) -> bool {
        let is_expected = self.waits_for == Some(id);
        if is_expected {
            self.waits_for = None;
        }
        is_expected
    }
}

pub(crate) fn session_link(origin: &str, session: Uuid) -> String {
    format!("{origin}/#/session/{session}")
}
