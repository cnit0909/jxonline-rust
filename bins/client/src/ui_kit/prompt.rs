//! Unified modal prompt (`ModalPrompt`) supporting `Number`, `Text`, and `Confirm` modes.
//!
//! Uses a single `UiSurfaceKind::ModalPrompt`, automatically claims `KeyboardFocusOwner::ModalPrompt`
//! while open, and closes cleanly on `Esc` via `ui_manager::handle_escape_key` without opening `EscMenu`.

use bevy::input::keyboard::KeyboardInput;
use bevy::prelude::*;

use crate::audio::{Audio, UiSound};
use crate::bitmap_font::BitmapText;
use crate::ui_kit::focus::{KeyboardFocusOwner, UiKeyboardFocus};
use crate::ui_kit::hit_test;
use crate::ui_kit::input::{InputOutcome, NumberField, TextField};
use crate::ui_manager::{UiLayer, UiPointerState, UiSurface, UiSurfaceKind};
use crate::{Form, Net};

/// Prompt variant inside [`ActivePrompt`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptKind {
    Number {
        field: NumberField,
        show_step_buttons: bool,
        subtitle: String,
    },
    Text {
        field: TextField,
        placeholder: String,
    },
    Confirm {
        message: String,
    },
}

/// Value returned in [`ModalPromptResult`] upon confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptValue {
    Number(i64),
    Text(String),
    Confirmed,
}

/// Currently active modal prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivePrompt {
    pub tag: &'static str,
    pub title: String,
    pub confirm_label: String,
    pub cancel_label: String,
    pub kind: PromptKind,
    /// Optional wire command template (e.g. `"trade_open {value}"` or `"box_deposit {value}"`).
    /// When set, [`update_modal_prompt`] sends the formatted command over [`Net`] automatically.
    pub wire_template: Option<String>,
}

impl ActivePrompt {
    pub fn with_confirm_label(mut self, label: impl Into<String>) -> Self {
        self.confirm_label = label.into();
        self
    }

    pub fn with_cancel_label(mut self, label: impl Into<String>) -> Self {
        self.cancel_label = label.into();
        self
    }

    pub fn with_wire_template(mut self, template: impl Into<String>) -> Self {
        self.wire_template = Some(template.into());
        self
    }

    pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
        if let PromptKind::Number { subtitle: sub, .. } = &mut self.kind {
            *sub = subtitle.into();
        }
        self
    }

    pub fn with_step_buttons(mut self, show: bool) -> Self {
        if let PromptKind::Number {
            show_step_buttons, ..
        } = &mut self.kind
        {
            *show_step_buttons = show;
        }
        self
    }

    pub fn with_placeholder(mut self, placeholder: impl Into<String>) -> Self {
        if let PromptKind::Text {
            placeholder: ph, ..
        } = &mut self.kind
        {
            *ph = placeholder.into();
        }
        self
    }

    fn format_wire(&self, value: &PromptValue) -> Option<String> {
        let tpl = self.wire_template.as_deref()?;
        let rendered = match value {
            PromptValue::Number(v) => tpl.replace("{value}", &v.to_string()),
            PromptValue::Text(s) => tpl.replace("{value}", s).trim().to_string(),
            PromptValue::Confirmed => tpl.to_string(),
        };
        (!rendered.is_empty()).then_some(rendered)
    }
}

/// Emitted whenever [`ModalPromptState`] finishes via confirmation or cancellation.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct ModalPromptResult {
    pub tag: &'static str,
    pub value: Option<PromptValue>,
}

/// Single global resource owning the active modal prompt.
#[derive(Resource, Default, Debug)]
pub struct ModalPromptState {
    pub active: Option<ActivePrompt>,
}

impl ModalPromptState {
    pub fn is_open(&self) -> bool {
        self.active.is_some()
    }

    pub fn open_number(
        &mut self,
        tag: &'static str,
        title: impl Into<String>,
        field: NumberField,
    ) -> &mut ActivePrompt {
        self.active = Some(ActivePrompt {
            tag,
            title: title.into(),
            confirm_label: "Xác nhận".into(),
            cancel_label: "Hủy".into(),
            kind: PromptKind::Number {
                field,
                show_step_buttons: true,
                subtitle: String::new(),
            },
            wire_template: None,
        });
        self.active.as_mut().expect("just inserted")
    }

    pub fn open_text(
        &mut self,
        tag: &'static str,
        title: impl Into<String>,
        field: TextField,
    ) -> &mut ActivePrompt {
        self.active = Some(ActivePrompt {
            tag,
            title: title.into(),
            confirm_label: "Xác nhận".into(),
            cancel_label: "Hủy".into(),
            kind: PromptKind::Text {
                field,
                placeholder: String::new(),
            },
            wire_template: None,
        });
        self.active.as_mut().expect("just inserted")
    }

    pub fn open_confirm(
        &mut self,
        tag: &'static str,
        title: impl Into<String>,
        message: impl Into<String>,
    ) -> &mut ActivePrompt {
        self.active = Some(ActivePrompt {
            tag,
            title: title.into(),
            confirm_label: "Đồng ý".into(),
            cancel_label: "Hủy".into(),
            kind: PromptKind::Confirm {
                message: message.into(),
            },
            wire_template: None,
        });
        self.active.as_mut().expect("just inserted")
    }

    /// Submit the active prompt, returning `(ModalPromptResult, optional_wire_command)`.
    pub fn submit(&mut self) -> Option<(ModalPromptResult, Option<String>)> {
        let prompt = self.active.take()?;
        let val = match &prompt.kind {
            PromptKind::Number { field, .. } => PromptValue::Number(field.value()),
            PromptKind::Text { field, .. } => PromptValue::Text(field.trimmed().to_string()),
            PromptKind::Confirm { .. } => PromptValue::Confirmed,
        };
        let wire = prompt.format_wire(&val);
        Some((
            ModalPromptResult {
                tag: prompt.tag,
                value: Some(val),
            },
            wire,
        ))
    }

    /// Cancel the active prompt without sending any command.
    pub fn cancel(&mut self) -> Option<ModalPromptResult> {
        let prompt = self.active.take()?;
        Some(ModalPromptResult {
            tag: prompt.tag,
            value: None,
        })
    }

    /// Process one keyboard event for the active prompt.
    /// Note: `Esc` is handled centrally by `ui_manager::handle_escape_key`, so `Key::Escape`
    /// is intentionally left unhandled here to avoid double-handling in the same frame.
    pub fn handle_key(&mut self, ev: &KeyboardInput) -> Option<(ModalPromptResult, Option<String>)> {
        let prompt = self.active.as_mut()?;
        let outcome = match &mut prompt.kind {
            PromptKind::Number { field, .. } => field.handle_key(ev),
            PromptKind::Text { field, .. } => field.handle_key(ev),
            PromptKind::Confirm { .. } => {
                if ev.state == bevy::input::ButtonState::Pressed
                    && ev.logical_key == bevy::input::keyboard::Key::Enter
                {
                    InputOutcome::Submit
                } else {
                    InputOutcome::Unchanged
                }
            }
        };
        match outcome {
            InputOutcome::Submit => self.submit(),
            InputOutcome::Cancel | InputOutcome::Changed | InputOutcome::Unchanged => None,
        }
    }
}

#[derive(Component)]
pub struct ModalPromptRoot;

#[derive(Component)]
pub struct ModalPromptTitle;

#[derive(Component)]
pub struct ModalPromptBody;

#[derive(Component)]
pub struct ModalPromptInputRow;

#[derive(Component)]
pub struct ModalPromptInputText;

#[derive(Component)]
pub struct ModalPromptStepRow;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum ModalPromptBtn {
    StepDown,
    StepUp,
    Max,
    Confirm,
    Cancel,
}

#[derive(Component)]
pub struct ModalPromptBtnLabel(pub ModalPromptBtn);

const PROMPT_BG: Color = Color::srgba(0.08, 0.07, 0.05, 0.96);
const PROMPT_BORDER: Color = Color::srgb_u8(168, 138, 82);
const INPUT_BG: Color = Color::srgba(0.03, 0.03, 0.03, 0.92);
const BTN_BG: Color = Color::srgb_u8(54, 44, 30);
const BTN_HOVER: Color = Color::srgb_u8(84, 68, 44);
const TEXT_GOLD: Color = Color::srgb_u8(255, 232, 128);
const TEXT_BTN: Color = Color::srgb_u8(255, 250, 196);
const TEXT_MUTED: Color = Color::srgb_u8(170, 162, 142);

/// Spawns the single shared [`ModalPromptRoot`] widget at `UiLayer::POPUP + 4`.
pub fn spawn_modal_prompt(commands: &mut Commands) {
    commands
        .spawn((
            Node {
                display: Display::None,
                position_type: PositionType::Absolute,
                left: Val::Percent(35.0),
                top: Val::Percent(33.0),
                width: Val::Px(330.0),
                padding: UiRect::all(Val::Px(12.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            GlobalZIndex(UiLayer::POPUP + 4),
            UiSurface::new(UiSurfaceKind::ModalPrompt, UiLayer::POPUP + 4),
            BackgroundColor(PROMPT_BG),
            BorderColor::all(PROMPT_BORDER),
            ModalPromptRoot,
        ))
        .with_children(|root| {
            root.spawn((BitmapText::label("", 12.0, TEXT_GOLD), ModalPromptTitle));
            root.spawn((
                BitmapText::label("", 12.0, Color::srgb_u8(220, 215, 200)),
                Node {
                    display: Display::None,
                    ..default()
                },
                ModalPromptBody,
            ));
            root.spawn((
                Node {
                    display: Display::None,
                    width: Val::Percent(100.0),
                    min_height: Val::Px(26.0),
                    padding: UiRect::axes(Val::Px(6.0), Val::Px(4.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(INPUT_BG),
                BorderColor::all(PROMPT_BORDER),
                ModalPromptInputRow,
            ))
            .with_children(|box_node| {
                box_node.spawn((
                    BitmapText::label("", 12.0, Color::WHITE),
                    ModalPromptInputText,
                ));
            });

            root.spawn((
                Node {
                    display: Display::None,
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::FlexStart,
                    column_gap: Val::Px(6.0),
                    ..default()
                },
                ModalPromptStepRow,
            ))
            .with_children(|row| {
                for (btn, title) in [
                    (ModalPromptBtn::StepDown, "-"),
                    (ModalPromptBtn::StepUp, "+"),
                    (ModalPromptBtn::Max, "Tối đa"),
                ] {
                    row.spawn((
                        Node {
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(3.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            ..default()
                        },
                        BackgroundColor(BTN_BG),
                        BorderColor::all(PROMPT_BORDER),
                        btn,
                    ))
                    .with_children(|b| {
                        b.spawn((BitmapText::label(title, 12.0, TEXT_BTN), ModalPromptBtnLabel(btn)));
                    });
                }
            });

            root.spawn(Node {
                width: Val::Percent(100.0),
                justify_content: JustifyContent::FlexEnd,
                column_gap: Val::Px(8.0),
                ..default()
            })
            .with_children(|row| {
                for (btn, title) in [
                    (ModalPromptBtn::Confirm, "Xác nhận"),
                    (ModalPromptBtn::Cancel, "Hủy"),
                ] {
                    row.spawn((
                        Node {
                            padding: UiRect::axes(Val::Px(10.0), Val::Px(4.0)),
                            border: UiRect::all(Val::Px(1.0)),
                            ..default()
                        },
                        BackgroundColor(BTN_BG),
                        BorderColor::all(PROMPT_BORDER),
                        btn,
                    ))
                    .with_children(|b| {
                        b.spawn((BitmapText::label(title, 12.0, TEXT_BTN), ModalPromptBtnLabel(btn)));
                    });
                }
            });
        });
}

/// Handles keyboard input, focus ownership, and button clicks for the shared [`ModalPromptState`].
#[allow(clippy::too_many_arguments)]
pub fn update_modal_prompt(
    form: Res<Form>,
    net: Option<Res<Net>>,
    audio: Option<Res<Audio>>,
    mut pointer: ResMut<UiPointerState>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut kb_focus: ResMut<UiKeyboardFocus>,
    mut state: ResMut<ModalPromptState>,
    mut results: Option<ResMut<Messages<ModalPromptResult>>>,
    mut keyboard: MessageReader<KeyboardInput>,
    mut btn_q: Query<(&ModalPromptBtn, &ComputedNode, &UiGlobalTransform, &mut BackgroundColor)>,
) {
    if !form.in_game {
        if state.is_open() {
            state.active = None;
        }
        kb_focus.release(KeyboardFocusOwner::ModalPrompt);
        keyboard.clear();
        return;
    }
    if !state.is_open() {
        kb_focus.release(KeyboardFocusOwner::ModalPrompt);
        keyboard.clear();
        return;
    }
    kb_focus.claim(KeyboardFocusOwner::ModalPrompt);

    for ev in keyboard.read() {
        if let Some((res, wire)) = state.handle_key(ev) {
            kb_focus.release(KeyboardFocusOwner::ModalPrompt);
            if let (Some(cmd), Some(net)) = (wire, net.as_deref()) {
                let _ = net.tx.send(cmd);
            }
            if let Some(audio) = audio.as_deref() {
                audio.play_ui(UiSound::WndOpenClose);
            }
            if let Some(msgs) = &mut results {
                msgs.write(res);
            }
            return;
        }
    }

    if !pointer.allows(UiSurfaceKind::ModalPrompt) {
        for (_, _, _, mut bg) in &mut btn_q {
            bg.0 = BTN_BG;
        }
        return;
    }
    let cursor = pointer.cursor_phys;
    let released = mouse.just_released(MouseButton::Left) && pointer.allows_left(UiSurfaceKind::ModalPrompt);
    for (btn, node, tf, mut bg) in &mut btn_q {
        let hot = cursor.is_some_and(|pt| hit_test(node, tf, pt));
        bg.0 = if hot { BTN_HOVER } else { BTN_BG };
        if hot && released {
            pointer.consume_left();
            match btn {
                ModalPromptBtn::StepDown => {
                    if let Some(ActivePrompt {
                        kind: PromptKind::Number { field, .. },
                        ..
                    }) = state.active.as_mut()
                    {
                        field.step(-1);
                    }
                }
                ModalPromptBtn::StepUp => {
                    if let Some(ActivePrompt {
                        kind: PromptKind::Number { field, .. },
                        ..
                    }) = state.active.as_mut()
                    {
                        field.step(1);
                    }
                }
                ModalPromptBtn::Max => {
                    if let Some(ActivePrompt {
                        kind: PromptKind::Number { field, .. },
                        ..
                    }) = state.active.as_mut()
                    {
                        field.set_max();
                    }
                }
                ModalPromptBtn::Confirm => {
                    if let Some((res, wire)) = state.submit() {
                        kb_focus.release(KeyboardFocusOwner::ModalPrompt);
                        if let (Some(cmd), Some(net)) = (wire, net.as_deref()) {
                            let _ = net.tx.send(cmd);
                        }
                        if let Some(audio) = audio.as_deref() {
                            audio.play_ui(UiSound::WndOpenClose);
                        }
                        if let Some(msgs) = &mut results {
                            msgs.write(res);
                        }
                    }
                }
                ModalPromptBtn::Cancel => {
                    if let Some(res) = state.cancel() {
                        kb_focus.release(KeyboardFocusOwner::ModalPrompt);
                        if let Some(audio) = audio.as_deref() {
                            audio.play_ui(UiSound::WndOpenClose);
                        }
                        if let Some(msgs) = &mut results {
                            msgs.write(res);
                        }
                    }
                }
            }
            return;
        }
    }
}

/// Synchronizes [`ModalPromptRoot`] widgets with [`ModalPromptState`].
#[allow(clippy::too_many_arguments)]
pub fn sync_modal_prompt(
    state: Res<ModalPromptState>,
    mut root_q: Query<
        &mut Node,
        (
            With<ModalPromptRoot>,
            Without<ModalPromptBody>,
            Without<ModalPromptInputRow>,
            Without<ModalPromptStepRow>,
        ),
    >,
    mut title_q: Query<
        &mut BitmapText,
        (
            With<ModalPromptTitle>,
            Without<ModalPromptBody>,
            Without<ModalPromptInputText>,
            Without<ModalPromptBtnLabel>,
        ),
    >,
    mut body_q: Query<
        (&mut Node, &mut BitmapText),
        (
            With<ModalPromptBody>,
            Without<ModalPromptRoot>,
            Without<ModalPromptInputRow>,
            Without<ModalPromptStepRow>,
            Without<ModalPromptTitle>,
            Without<ModalPromptInputText>,
            Without<ModalPromptBtnLabel>,
        ),
    >,
    mut input_row_q: Query<
        &mut Node,
        (
            With<ModalPromptInputRow>,
            Without<ModalPromptRoot>,
            Without<ModalPromptBody>,
            Without<ModalPromptStepRow>,
        ),
    >,
    mut input_text_q: Query<
        &mut BitmapText,
        (
            With<ModalPromptInputText>,
            Without<ModalPromptTitle>,
            Without<ModalPromptBody>,
            Without<ModalPromptBtnLabel>,
        ),
    >,
    mut step_row_q: Query<
        &mut Node,
        (
            With<ModalPromptStepRow>,
            Without<ModalPromptRoot>,
            Without<ModalPromptBody>,
            Without<ModalPromptInputRow>,
        ),
    >,
    mut btn_label_q: Query<
        (&ModalPromptBtnLabel, &mut BitmapText),
        (
            Without<ModalPromptTitle>,
            Without<ModalPromptBody>,
            Without<ModalPromptInputText>,
        ),
    >,
) {
    let display = if state.is_open() {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut root_q {
        if node.display != display {
            node.display = display;
        }
    }
    let Some(prompt) = state.active.as_ref() else {
        return;
    };
    for mut txt in &mut title_q {
        if txt.text != prompt.title {
            txt.text = prompt.title.clone();
        }
    }
    let (body_text, show_input, input_display, input_color, show_steps) = match &prompt.kind {
        PromptKind::Number {
            field,
            show_step_buttons,
            subtitle,
        } => (
            subtitle.clone(),
            true,
            field.display_with_caret(true),
            Color::WHITE,
            *show_step_buttons,
        ),
        PromptKind::Text { field, placeholder } => {
            let (shown, color) = if field.value.is_empty() && !placeholder.is_empty() {
                (placeholder.clone(), TEXT_MUTED)
            } else {
                (field.display_with_caret(true), Color::WHITE)
            };
            (String::new(), true, shown, color, false)
        }
        PromptKind::Confirm { message } => (message.clone(), false, String::new(), Color::WHITE, false),
    };
    for (mut node, mut txt) in &mut body_q {
        let want = if body_text.is_empty() {
            Display::None
        } else {
            Display::Flex
        };
        if node.display != want {
            node.display = want;
        }
        if txt.text != body_text {
            txt.text = body_text.clone();
        }
    }
    for mut node in &mut input_row_q {
        let want = if show_input { Display::Flex } else { Display::None };
        if node.display != want {
            node.display = want;
        }
    }
    if show_input {
        for mut txt in &mut input_text_q {
            if txt.text != input_display {
                txt.text = input_display.clone();
            }
            if txt.color != input_color {
                txt.color = input_color;
            }
        }
    }
    for mut node in &mut step_row_q {
        let want = if show_steps { Display::Flex } else { Display::None };
        if node.display != want {
            node.display = want;
        }
    }
    for (lbl, mut txt) in &mut btn_label_q {
        let want = match lbl.0 {
            ModalPromptBtn::Confirm => Some(prompt.confirm_label.as_str()),
            ModalPromptBtn::Cancel => Some(prompt.cancel_label.as_str()),
            _ => None,
        };
        if let Some(want) = want {
            if txt.text != want {
                txt.text = want.to_string();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::keyboard::Key;
    use bevy::input::ButtonState;

    fn press(key: Key) -> KeyboardInput {
        KeyboardInput {
            key_code: KeyCode::Unidentified(bevy::input::keyboard::NativeKeyCode::Unidentified),
            logical_key: key,
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        }
    }

    #[test]
    fn modal_prompt_number_text_and_confirm_flows() {
        let mut st = ModalPromptState::default();

        // 1. Number prompt with wire template
        st.open_number("deposit", "Gửi tiền vào rương", NumberField::new(1, 1000))
            .wire_template = Some("box_deposit {value}".into());
        assert!(st.is_open());
        assert!(st.handle_key(&press(Key::Character("250".into()))).is_none());
        let (res, wire) = st.handle_key(&press(Key::Enter)).expect("Enter submits");
        assert_eq!(res, ModalPromptResult { tag: "deposit", value: Some(PromptValue::Number(250)) });
        assert_eq!(wire.as_deref(), Some("box_deposit 250"));
        assert!(!st.is_open());

        // 2. Text prompt with UTF-8 byte cap
        st.open_text("trade_banner", "Lời rao", TextField::new().with_max_bytes(20))
            .wire_template = Some("trade_open {value}".into());
        st.handle_key(&press(Key::Character("Bán đồ".into())));
        let (res, wire) = st.submit().expect("submit");
        assert_eq!(
            res,
            ModalPromptResult {
                tag: "trade_banner",
                value: Some(PromptValue::Text("Bán đồ".into()))
            }
        );
        assert_eq!(wire.as_deref(), Some("trade_open Bán đồ"));

        // 3. Confirm prompt + cancel
        st.open_confirm("leave_tong", "Rời bang", "Bạn chắc chắn muốn rời bang?");
        let res = st.cancel().expect("cancel");
        assert_eq!(res, ModalPromptResult { tag: "leave_tong", value: None });
        assert!(!st.is_open());
    }

    #[test]
    fn update_modal_prompt_claims_and_releases_keyboard_focus_and_sends_wire() {
        let mut world = World::new();
        let (tx, rx) = std::sync::mpsc::channel();
        let (_, r_in) = std::sync::mpsc::channel();
        world.insert_resource(Net { tx, rx: std::sync::Mutex::new(r_in) });
        world.insert_resource(Form { in_game: true, ..Default::default() });
        world.insert_resource(Audio::silent());
        world.init_resource::<UiPointerState>();
        world.init_resource::<ButtonInput<MouseButton>>();
        world.init_resource::<UiKeyboardFocus>();
        world.init_resource::<ModalPromptState>();
        world.init_resource::<Messages<ModalPromptResult>>();
        world.init_resource::<Messages<KeyboardInput>>();

        world
            .resource_mut::<ModalPromptState>()
            .open_number("split", "Tách vật phẩm", NumberField::new(1, 50).with_initial(10))
            .wire_template = Some("bag_split 1 {value}".into());

        let mut schedule = Schedule::default();
        schedule.add_systems(update_modal_prompt);

        // Frame 1: open -> claims ModalPrompt keyboard focus
        schedule.run(&mut world);
        assert!(world.resource::<UiKeyboardFocus>().is_owned_by(KeyboardFocusOwner::ModalPrompt));
        assert!(world.resource::<UiKeyboardFocus>().is_blocked());

        // Frame 2: press Enter -> submits, releases focus, sends wire command, emits result
        world.write_message(press(Key::Enter));
        schedule.run(&mut world);
        assert!(!world.resource::<ModalPromptState>().is_open());
        assert!(!world.resource::<UiKeyboardFocus>().is_blocked());
        assert_eq!(rx.try_recv().unwrap(), "bag_split 1 10");

        let msgs = world.resource::<Messages<ModalPromptResult>>();
        let mut cursor = msgs.get_cursor();
        let items: Vec<_> = cursor.read(msgs).cloned().collect();
        assert_eq!(
            items,
            vec![ModalPromptResult {
                tag: "split",
                value: Some(PromptValue::Number(10)),
            }]
        );
    }
}
