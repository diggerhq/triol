//! Input-method hook: every keyDown passes through an [`InputMethod`] before it becomes text,
//! as NSTextInputContext hands events to the active input source. The NSEvent stream itself is
//! unchanged by the input method; what changes is the text action the focused view receives.
use crate::keys::{COMMAND, CONTROL};
use crate::nsevent::{Chars, NsEvent, KEY_DOWN};

/// What an input method does with a keyDown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImeAction {
    /// Not handled: the key's own characters apply.
    Pass,
    /// Swallowed (e.g. composing state changed with nothing to show).
    Consume,
    /// Insert this text, ending any composition.
    Commit(Chars),
    /// Show this as marked (in-progress) text.
    Mark(Chars),
}

pub trait InputMethod {
    fn key_down(&mut self, ev: &NsEvent) -> ImeAction;
}

/// No input method: every key passes.
pub struct Direct;

impl InputMethod for Direct {
    fn key_down(&mut self, _: &NsEvent) -> ImeAction {
        ImeAction::Pass
    }
}

/// What the focused view receives for one event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAction {
    None,
    /// insertText:
    Insert(Chars),
    /// setMarkedText:
    Mark(Chars),
    /// A key the view handles as a command (doCommandBySelector: / key equivalent).
    Command(u16),
}

/// Route one NSEvent through `im`.
pub fn dispatch(im: &mut dyn InputMethod, ev: &NsEvent) -> TextAction {
    let NsEvent::Key {
        kind: KEY_DOWN,
        code,
        flags,
        chars,
        ..
    } = *ev
    else {
        return TextAction::None;
    };
    match im.key_down(ev) {
        ImeAction::Consume => TextAction::None,
        ImeAction::Commit(c) => TextAction::Insert(c),
        ImeAction::Mark(c) => TextAction::Mark(c),
        ImeAction::Pass => {
            let printable = chars
                .as_slice()
                .iter()
                .all(|&c| c >= 0x20 && c != 0x7f && !(0xf700..0xf900).contains(&c));
            if flags & (COMMAND | CONTROL) != 0 || chars.is_empty() || !printable {
                TextAction::Command(code)
            } else {
                TextAction::Insert(chars)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::Keyboard;
    use crate::layout::Layout;
    use crate::Output;

    /// Test input method: "k" then "a" composes か; Kana key (0x68) toggles it on.
    struct Kana {
        on: bool,
        pending: bool,
    }

    impl InputMethod for Kana {
        fn key_down(&mut self, ev: &NsEvent) -> ImeAction {
            let NsEvent::Key { code, chars, .. } = *ev else {
                return ImeAction::Pass;
            };
            if code == 0x68 {
                self.on = true;
                return ImeAction::Consume;
            }
            match (self.on, self.pending, chars.as_slice()) {
                (true, false, [0x6b]) => {
                    self.pending = true;
                    ImeAction::Mark(chars)
                }
                (true, true, [0x61]) => {
                    self.pending = false;
                    ImeAction::Commit(Chars::one(0x304b))
                }
                _ => ImeAction::Pass,
            }
        }
    }

    fn down(k: &mut Keyboard, code: u16) -> NsEvent {
        match k.key(code, 1) {
            Some(Output::Event(e)) => e,
            o => panic!("{o:?}"),
        }
    }

    #[test]
    fn direct_and_hooked() {
        let mut k = Keyboard::new(Layout::by_id("jp").unwrap());
        let a = down(&mut k, 30);
        assert_eq!(
            dispatch(&mut Direct, &a),
            TextAction::Insert(Chars::one(0x61))
        );
        let ret = down(&mut k, 28);
        assert_eq!(dispatch(&mut Direct, &ret), TextAction::Command(0x24));

        let mut im = Kana {
            on: false,
            pending: false,
        };
        let kana = down(&mut k, 122);
        assert_eq!(dispatch(&mut im, &kana), TextAction::None);
        let kk = down(&mut k, 37);
        assert_eq!(dispatch(&mut im, &kk), TextAction::Mark(Chars::one(0x6b)));
        assert_eq!(
            dispatch(&mut im, &a),
            TextAction::Insert(Chars::one(0x304b))
        );
    }
}
