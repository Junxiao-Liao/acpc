use std::borrow::Cow;

use rust_i18n::t;
use uuid::Uuid;

use crate::strings::bridge;
use crate::tui_app::text_input::TextInput;

const TOKEN_MASK: &str = "••••••••";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BridgeField {
    Host,
    Email,
    Code,
    Token,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BridgeButton {
    SendCode,
    SignIn,
    SendAgain,
    UseToken,
    UseEmail,
    Connect,
    Disconnect,
    Forget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BridgeSlot {
    Field(BridgeField),
    Button(BridgeButton),
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct CodeRecipient {
    pub host: String,
    pub email: String,
}

pub(crate) struct SignInRequest {
    pub id: Uuid,
    pub origin: String,
    pub step: SignInStep,
}

pub(crate) enum SignInStep {
    SendCode(CodeRecipient),
    EnterCode { email: String, code: String },
}

#[derive(Clone)]
pub(crate) struct PendingAnswer {
    pub id: Uuid,
    pub button: BridgeButton,
}

#[derive(Clone)]
pub(crate) struct BridgeOverlay {
    pub origin: TextInput,
    pub email: TextInput,
    pub code: TextInput,
    pub token: TextInput,
    pub focused: usize,
    pub enabled: bool,
    pub has_saved_token: bool,
    pub enters_token: bool,
    pub code_sent_to: Option<CodeRecipient>,
    pub waits_for: Option<PendingAnswer>,
    pub error: String,
}

impl BridgeOverlay {
    pub(crate) fn new(
        origin: Option<String>,
        enabled: bool,
        has_saved_token: bool,
        error: String,
    ) -> Self {
        let filled = |text: Option<String>| {
            let mut input = TextInput::default();
            if let Some(text) = text {
                input.set_value(text);
            }
            input
        };
        Self {
            origin: filled(origin),
            email: TextInput::default(),
            code: TextInput::default(),
            token: filled(has_saved_token.then(|| TOKEN_MASK.to_owned())),
            focused: 0,
            enabled,
            has_saved_token,
            enters_token: has_saved_token,
            code_sent_to: None,
            waits_for: None,
            error,
        }
    }

    pub(crate) fn recipient(&self) -> CodeRecipient {
        CodeRecipient {
            host: self.origin.value().trim().to_owned(),
            email: self.email.value().trim().to_owned(),
        }
    }

    fn has_sent_code(&self) -> bool {
        self.code_sent_to.as_ref() == Some(&self.recipient())
    }

    pub(crate) fn fields(&self) -> &'static [BridgeField] {
        match (self.enters_token, self.has_sent_code()) {
            (true, _) => &[BridgeField::Host, BridgeField::Token],
            (false, false) => &[BridgeField::Host, BridgeField::Email],
            (false, true) => &[BridgeField::Host, BridgeField::Email, BridgeField::Code],
        }
    }

    pub(crate) fn buttons(&self) -> Vec<BridgeButton> {
        let entering: &[BridgeButton] = match (self.enters_token, self.has_sent_code()) {
            (true, _) => &[BridgeButton::Connect, BridgeButton::UseEmail],
            (false, false) => &[BridgeButton::SendCode, BridgeButton::UseToken],
            (false, true) => &[BridgeButton::SignIn, BridgeButton::SendAgain],
        };
        let leaving = match (self.enabled, self.has_saved_token) {
            (true, _) => Some(BridgeButton::Disconnect),
            (false, true) => Some(BridgeButton::Forget),
            (false, false) => None,
        };
        entering.iter().copied().chain(leaving).collect()
    }

    pub(crate) fn slots(&self) -> Vec<BridgeSlot> {
        let fields = self.fields().iter().copied().map(BridgeSlot::Field);
        let buttons = self.buttons().into_iter().map(BridgeSlot::Button);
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
            BridgeField::Host => &self.origin,
            BridgeField::Email => &self.email,
            BridgeField::Code => &self.code,
            BridgeField::Token => &self.token,
        }
    }

    pub(crate) fn input_mut(&mut self, field: BridgeField) -> &mut TextInput {
        match field {
            BridgeField::Host => &mut self.origin,
            BridgeField::Email => &mut self.email,
            BridgeField::Code => &mut self.code,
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
        let is_waiting = self
            .waits_for
            .as_ref()
            .is_some_and(|waiting| waiting.button == button);
        match button {
            BridgeButton::SignIn if is_waiting => t!(bridge::BUTTON_SIGNING_IN),
            _ if is_waiting => t!(bridge::BUTTON_SENDING),
            BridgeButton::SendCode => t!(bridge::BUTTON_SEND_CODE),
            BridgeButton::SignIn => t!(bridge::BUTTON_SIGN_IN),
            BridgeButton::SendAgain => t!(bridge::BUTTON_SEND_AGAIN),
            BridgeButton::UseToken => t!(bridge::BUTTON_USE_TOKEN),
            BridgeButton::UseEmail => t!(bridge::BUTTON_USE_EMAIL),
            BridgeButton::Connect if self.enabled => t!(bridge::PRIMARY_RECONNECT),
            BridgeButton::Connect => t!(bridge::PRIMARY_CONNECT),
            BridgeButton::Disconnect => t!(bridge::SECONDARY_DISCONNECT),
            BridgeButton::Forget => t!(bridge::SECONDARY_FORGET),
        }
    }

    pub(crate) fn typed_token(&self) -> Option<String> {
        let value = self.token.value().trim();
        (value != TOKEN_MASK).then(|| value.to_owned())
    }

    pub(crate) fn has_token(&self) -> bool {
        self.typed_token()
            .map_or(self.has_saved_token, |token| !token.is_empty())
    }

    pub(crate) fn takes_answer(&mut self, id: Uuid) -> bool {
        let is_expected = self
            .waits_for
            .as_ref()
            .is_some_and(|waiting| waiting.id == id);
        if is_expected {
            self.waits_for = None;
        }
        is_expected
    }
}
