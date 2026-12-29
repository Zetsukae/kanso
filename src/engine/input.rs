//! winit input, in Servo's words.

use egui::CursorIcon;
use servo::{
    ClipboardAction, Code, Cursor, DevicePoint, InputEvent, Key, KeyState, KeyboardEvent, Location,
    Modifiers, MouseButton, MouseButtonAction, MouseButtonEvent, MouseLeftViewportEvent,
    MouseMoveEvent, NamedKey, WebViewPoint, WheelDelta, WheelEvent, WheelMode,
};
use winit::event::{ElementState, KeyEvent, MouseButton as WinitButton, MouseScrollDelta};
use winit::keyboard::{Key as WinitKey, KeyCode, KeyLocation, ModifiersState, PhysicalKey};

/// Pixels per wheel notch, the same as servoshell.
const LINE_HEIGHT: f64 = 76.0;

fn point(at: egui::Pos2) -> WebViewPoint {
    DevicePoint::new(at.x, at.y).into()
}

pub fn pointer_moved(at: egui::Pos2) -> InputEvent {
    InputEvent::MouseMove(MouseMoveEvent::new(point(at)))
}

pub fn pointer_left() -> InputEvent {
    InputEvent::MouseLeftViewport(MouseLeftViewportEvent::default())
}

pub fn button(state: ElementState, button: WinitButton, at: egui::Pos2) -> InputEvent {
    let action = match state {
        ElementState::Pressed => MouseButtonAction::Down,
        ElementState::Released => MouseButtonAction::Up,
    };
    let button = match button {
        WinitButton::Left => MouseButton::Primary,
        WinitButton::Right => MouseButton::Secondary,
        WinitButton::Middle => MouseButton::Auxiliary,
        WinitButton::Back => MouseButton::Back,
        WinitButton::Forward => MouseButton::Forward,
        WinitButton::Other(n) => MouseButton::Other(n),
    };
    InputEvent::MouseButton(MouseButtonEvent::new(action, button, point(at)))
}

pub fn wheel(delta: MouseScrollDelta, at: egui::Pos2, modifiers: ModifiersState) -> InputEvent {
    let (x, y, mode) = match delta {
        MouseScrollDelta::LineDelta(x, y) => (
            f64::from(x) * LINE_HEIGHT,
            f64::from(y) * LINE_HEIGHT,
            WheelMode::DeltaLine,
        ),
        MouseScrollDelta::PixelDelta(d) => (d.x, d.y, WheelMode::DeltaPixel),
    };
    let delta = WheelDelta { x, y, z: 0.0, mode };
    InputEvent::Wheel(WheelEvent::new(delta, point(at), to_modifiers(modifiers)))
}

/// Servo leaves the clipboard shortcuts to the browser.
pub fn clipboard(event: &KeyEvent, modifiers: ModifiersState) -> Option<InputEvent> {
    if event.state != ElementState::Pressed
        || !crate::shortcuts::is_command(modifiers)
        || modifiers.shift_key()
    {
        return None;
    }
    let WinitKey::Character(c) = &event.logical_key else {
        return None;
    };
    let action = match c.to_lowercase().as_str() {
        "c" => ClipboardAction::Copy,
        "x" => ClipboardAction::Cut,
        "v" => ClipboardAction::Paste,
        _ => return None,
    };
    Some(InputEvent::EditingAction(action))
}

pub fn keyboard(event: &KeyEvent, modifiers: ModifiersState) -> InputEvent {
    let key = to_key(&event.logical_key);
    let mut modifiers = to_modifiers(modifiers);
    // Windows reports AltGr as Ctrl+Alt. With those set, `@` or `#` would be
    // taken for a shortcut instead of being typed.
    if matches!(key, Key::Character(_)) && modifiers.contains(Modifiers::CONTROL | Modifiers::ALT) {
        modifiers -= Modifiers::CONTROL | Modifiers::ALT;
    }
    InputEvent::Keyboard(KeyboardEvent::new_without_event(
        match event.state {
            ElementState::Pressed => KeyState::Down,
            ElementState::Released => KeyState::Up,
        },
        key,
        to_code(event.physical_key),
        match event.location {
            KeyLocation::Standard => Location::Standard,
            KeyLocation::Left => Location::Left,
            KeyLocation::Right => Location::Right,
            KeyLocation::Numpad => Location::Numpad,
        },
        modifiers,
        event.repeat,
        false,
    ))
}

/// Both libraries name their keys after the W3C standard, so the name is the
/// conversion. The exceptions are listed.
fn to_key(key: &WinitKey) -> Key {
    let named = match key {
        WinitKey::Character(c) => return Key::Character(c.as_str().into()),
        WinitKey::Named(winit::keyboard::NamedKey::Space) => return Key::Character(" ".into()),
        WinitKey::Named(winit::keyboard::NamedKey::Super) => NamedKey::Meta,
        WinitKey::Named(named) => format!("{named:?}")
            .parse()
            .unwrap_or(NamedKey::Unidentified),
        WinitKey::Dead(_) => NamedKey::Dead,
        WinitKey::Unidentified(_) => NamedKey::Unidentified,
    };
    Key::Named(named)
}

fn to_code(key: PhysicalKey) -> Code {
    match key {
        PhysicalKey::Code(KeyCode::SuperLeft) => Code::MetaLeft,
        PhysicalKey::Code(KeyCode::SuperRight) => Code::MetaRight,
        PhysicalKey::Code(code) => format!("{code:?}").parse().unwrap_or(Code::Unidentified),
        PhysicalKey::Unidentified(_) => Code::Unidentified,
    }
}

fn to_modifiers(state: ModifiersState) -> Modifiers {
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::CONTROL, state.control_key());
    modifiers.set(Modifiers::SHIFT, state.shift_key());
    modifiers.set(Modifiers::ALT, state.alt_key());
    modifiers.set(Modifiers::META, state.super_key());
    modifiers
}

pub fn cursor(cursor: Cursor) -> CursorIcon {
    match cursor {
        Cursor::None => CursorIcon::None,
        Cursor::Default => CursorIcon::Default,
        Cursor::Pointer => CursorIcon::PointingHand,
        Cursor::ContextMenu => CursorIcon::ContextMenu,
        Cursor::Help => CursorIcon::Help,
        Cursor::Progress => CursorIcon::Progress,
        Cursor::Wait => CursorIcon::Wait,
        Cursor::Cell => CursorIcon::Cell,
        Cursor::Crosshair => CursorIcon::Crosshair,
        Cursor::Text => CursorIcon::Text,
        Cursor::VerticalText => CursorIcon::VerticalText,
        Cursor::Alias => CursorIcon::Alias,
        Cursor::Copy => CursorIcon::Copy,
        Cursor::Move => CursorIcon::Move,
        Cursor::NoDrop => CursorIcon::NoDrop,
        Cursor::NotAllowed => CursorIcon::NotAllowed,
        Cursor::Grab => CursorIcon::Grab,
        Cursor::Grabbing => CursorIcon::Grabbing,
        Cursor::EResize => CursorIcon::ResizeEast,
        Cursor::NResize => CursorIcon::ResizeNorth,
        Cursor::NeResize => CursorIcon::ResizeNorthEast,
        Cursor::NwResize => CursorIcon::ResizeNorthWest,
        Cursor::SResize => CursorIcon::ResizeSouth,
        Cursor::SeResize => CursorIcon::ResizeSouthEast,
        Cursor::SwResize => CursorIcon::ResizeSouthWest,
        Cursor::WResize => CursorIcon::ResizeWest,
        Cursor::EwResize => CursorIcon::ResizeHorizontal,
        Cursor::NsResize => CursorIcon::ResizeVertical,
        Cursor::NeswResize => CursorIcon::ResizeNeSw,
        Cursor::NwseResize => CursorIcon::ResizeNwSe,
        Cursor::ColResize => CursorIcon::ResizeColumn,
        Cursor::RowResize => CursorIcon::ResizeRow,
        Cursor::AllScroll => CursorIcon::AllScroll,
        Cursor::ZoomIn => CursorIcon::ZoomIn,
        Cursor::ZoomOut => CursorIcon::ZoomOut,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::NamedKey as W;

    #[test]
    fn named_keys_convert_by_name() {
        for (from, to) in [
            (W::Enter, NamedKey::Enter),
            (W::Backspace, NamedKey::Backspace),
            (W::ArrowLeft, NamedKey::ArrowLeft),
            (W::Escape, NamedKey::Escape),
            (W::PageDown, NamedKey::PageDown),
            (W::F5, NamedKey::F5),
            (W::Control, NamedKey::Control),
            (W::AltGraph, NamedKey::AltGraph),
            (W::Super, NamedKey::Meta),
        ] {
            assert_eq!(to_key(&WinitKey::Named(from)), Key::Named(to));
        }
        assert_eq!(
            to_key(&WinitKey::Named(W::Space)),
            Key::Character(" ".into())
        );
    }

    #[test]
    fn physical_keys_convert_by_name() {
        for (from, to) in [
            (KeyCode::KeyA, Code::KeyA),
            (KeyCode::Digit1, Code::Digit1),
            (KeyCode::NumpadEnter, Code::NumpadEnter),
            (KeyCode::IntlBackslash, Code::IntlBackslash),
            (KeyCode::SuperLeft, Code::MetaLeft),
        ] {
            assert_eq!(to_code(PhysicalKey::Code(from)), to);
        }
    }
}
