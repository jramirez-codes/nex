//! What the on-screen keyboard typed or pasted, as events for the connect screen's fields.

/// What the on-screen keyboard typed or pasted since the last frame, as events for the connect
/// screen's text fields (called from `raw_input_hook` while the screen shows).
pub(in crate::app) fn take_typed(events: &mut Vec<egui::Event>) {
    typed_events(crate::platform::typed_text(), events);
}

/// `typed` as egui events: text as `Text`, its takebacks as Backspace presses, Enter as an
/// Enter press. The fields take text only, so pasted images are dropped.
fn typed_events(typed: impl IntoIterator<Item = crate::platform::Typed>, events: &mut Vec<egui::Event>) {
    use crate::platform::Typed;
    let key = |key, pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
    for typed in typed {
        let text = match typed {
            Typed::Paste(text) => text,
            Typed::Image(_) | Typed::ImageFailed(_) => continue,
            Typed::Enter => {
                events.extend([true, false].map(|pressed| key(egui::Key::Enter, pressed)));
                continue;
            }
            Typed::Text { delete, text } => {
                events.extend(std::iter::repeat_n([true, false], delete).flatten().map(|pressed| key(egui::Key::Backspace, pressed)));
                text
            }
        };
        if !text.is_empty() {
            events.push(egui::Event::Text(text));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::Typed;

    fn events(typed: Typed) -> Vec<egui::Event> {
        let mut events = Vec::new();
        typed_events([typed], &mut events);
        events
    }

    fn press(key: egui::Key) -> [egui::Event; 2] {
        [true, false].map(|pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE })
    }

    #[test]
    fn text_with_takebacks_becomes_backspaces_then_text() {
        let mut want = [press(egui::Key::Backspace), press(egui::Key::Backspace)].concat();
        want.push(egui::Event::Text("ab".into()));
        assert_eq!(events(Typed::Text { delete: 2, text: "ab".into() }), want);
    }

    #[test]
    fn paste_is_text_and_enter_is_a_key() {
        assert_eq!(events(Typed::Paste("x".into())), [egui::Event::Text("x".into())]);
        assert_eq!(events(Typed::Enter), press(egui::Key::Enter));
    }

    #[test]
    fn empty_text_adds_no_text_event() {
        assert_eq!(events(Typed::Text { delete: 1, text: String::new() }), press(egui::Key::Backspace));
    }
}
