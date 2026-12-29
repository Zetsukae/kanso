//! Kanso's keyboard shortcuts. They are matched on the typed character, so
//! they follow the user's keyboard layout.

use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::ui::{Command, OpenIn};

/// Ctrl, or Cmd on a Mac. AltGr (Ctrl+Alt on Windows) does not count.
pub fn is_command(modifiers: ModifiersState) -> bool {
    if cfg!(target_os = "macos") {
        modifiers.super_key()
    } else {
        modifiers.control_key() && !modifiers.alt_key()
    }
}

pub fn find(key: &Key, modifiers: ModifiersState) -> Option<Command> {
    let shift = modifiers.shift_key();
    match key {
        Key::Named(NamedKey::Tab) if modifiers.control_key() && !modifiers.alt_key() => {
            Some(Command::CycleTab(if shift { -1 } else { 1 }))
        }
        Key::Named(NamedKey::F5) => Some(Command::Reload),
        Key::Named(NamedKey::ArrowLeft) if modifiers == ModifiersState::ALT => Some(Command::Back),
        Key::Named(NamedKey::ArrowRight) if modifiers == ModifiersState::ALT => {
            Some(Command::Forward)
        }
        Key::Character(c) if is_command(modifiers) => match (c.to_lowercase().as_str(), shift) {
            ("l", false) => Some(Command::OpenBar(OpenIn::CurrentTab)),
            ("t", false) => Some(Command::OpenBar(OpenIn::NewTab)),
            ("w", false) => Some(Command::CloseFocusedTab),
            ("r", false) => Some(Command::Reload),
            ("b", false) => Some(Command::ToggleSidebar),
            ("b", true) => Some(Command::ToggleCompact),
            ("e", true) => Some(Command::ToggleSplit),
            ("+" | "=", _) => Some(Command::Zoom(Some(1.1))),
            ("-", _) => Some(Command::Zoom(Some(1.0 / 1.1))),
            ("0", _) => Some(Command::Zoom(None)),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;

    fn character(c: &str, modifiers: ModifiersState) -> Option<Command> {
        find(&Key::Character(c.into()), modifiers)
    }

    #[test]
    fn letters_need_exactly_the_right_modifiers() {
        let (ctrl, shift, alt) = (
            ModifiersState::CONTROL,
            ModifiersState::SHIFT,
            ModifiersState::ALT,
        );
        assert_eq!(
            character("l", ctrl),
            Some(Command::OpenBar(OpenIn::CurrentTab))
        );
        assert_eq!(
            character("L", ctrl),
            Some(Command::OpenBar(OpenIn::CurrentTab))
        );
        assert_eq!(character("l", ModifiersState::empty()), None);
        assert_eq!(character("B", ctrl | shift), Some(Command::ToggleCompact));
        // AltGr+E types the euro sign on many European keyboards.
        assert_eq!(character("e", ctrl | alt | shift), None);
    }

    #[test]
    fn plain_arrows_belong_to_the_page() {
        let left = Key::Named(NamedKey::ArrowLeft);
        assert_eq!(find(&left, ModifiersState::empty()), None);
        assert_eq!(find(&left, ModifiersState::ALT), Some(Command::Back));
    }
}
