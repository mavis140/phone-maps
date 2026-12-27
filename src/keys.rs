//! The keys, as the player has them in PengVIn's Mods menu. They count only while the map is open,
//! and what is used there neither the title nor the phone sees.
use pengvin_mod::{
    Host,
    actions::{ActionId, KeyChord, PadChord},
    input::*,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    /// Left, up, right, down, for as long as it is held.
    Move(usize),
    /// Nearer, farther, for as long as it is held.
    Zoom(usize),
    Step,
    Waypoint,
    Centre,
}
pub const COUNT: usize = 9;
/// What it does, its id and name in the menu, what the menu says of it, the key and the button.
const ALL: [(Do, &str, &str, &str, u8, u32); COUNT] = [
    (Do::Move(1), "move-up", "Move map up", "Hold to keep moving.", VK_UP, PAD_DPAD_UP),
    (Do::Move(3), "move-down", "Move map down", "Hold to keep moving.", VK_DOWN, PAD_DPAD_DOWN),
    (Do::Move(0), "move-left", "Move map left", "Hold to keep moving.", VK_LEFT, PAD_DPAD_LEFT),
    (Do::Move(2), "move-right", "Move map right", "Hold to keep moving.", VK_RIGHT, PAD_DPAD_RIGHT),
    (Do::Zoom(0), "zoom-in", "Zoom in", "Hold to keep zooming. The mouse wheel always zooms too.", VK_Q, 0),
    (Do::Zoom(1), "zoom-out", "Zoom out", "Hold to keep zooming. The mouse wheel always zooms too.", VK_E, 0),
    (Do::Step, "zoom-step", "Next zoom level", "Goes through four distances.", VK_TAB, PAD_Y),
    (Do::Waypoint, "waypoint", "Set or clear waypoint", "At the ring in the middle, once you have moved the map. A left click does it too.", VK_RETURN, PAD_A),
    (Do::Centre, "recentre", "Back to my location", "The map follows you again.", VK_SPACE, PAD_X),
];

pub struct Keys {
    ids: [ActionId; COUNT],
    bound: [(KeyChord, PadChord); COUNT],
    /// The key that holds each one now, or 0; and the controller.
    key: [u8; COUNT],
    pad: [Option<u32>; COUNT],
    /// The buttons that were held, by controller.
    was: [u32; 8],
}
impl Default for Keys {
    fn default() -> Self {
        let bound = ALL.map(|a| (KeyChord::key(a.4), PadChord::new(a.5)));
        Self { ids: [0; COUNT], bound, key: [0; COUNT], pad: [None; COUNT], was: [0; 8] }
    }
}
unsafe extern "C" fn nothing(_: usize, _: ActionId) {}
impl Keys {
    /// Puts them in the menu; only while the mod loads.
    pub fn register(host: Host) -> Self {
        let mut keys = Self::default();
        for (id, a) in keys.ids.iter_mut().zip(ALL) {
            let action = host.actions().action(a.1, a.2).description(a.3).default_key(KeyChord::key(a.4)).default_pad(PadChord::new(a.5));
            // Not consumed: they are the title's own keys whenever the map isn't open.
            *id = action.consume(false).on_trigger(nothing, 0).unwrap_or(0);
        }
        keys
    }
    /// Takes over what the player has set.
    pub fn refresh(&mut self, host: Host) {
        for (id, bound) in self.ids.iter().zip(&mut self.bound) {
            if let Some(now) = (*id != 0).then(|| host.actions_ext().get_binding(*id)).flatten() {
                *bound = now;
            }
        }
    }
    /// A key went down or up: whether it is the map's, and what it starts or ends.
    pub fn key(&mut self, vk: u8, down: bool, repeats: u16, modifiers: u8, open: bool) -> (bool, Option<(Do, bool)>) {
        let held = self.key.iter().position(|k| *k == vk);
        if !down {
            let Some(i) = held else { return (false, None) };
            self.key[i] = 0;
            return (false, Some((ALL[i].0, false)));
        }
        if !open || repeats > 0 || held.is_some() {
            return (open && held.is_some(), None);
        }
        // Shift may be held for something else, such as running; Ctrl and Alt have to be as set.
        let fits = |c: &KeyChord| c.vk == vk && (c.modifiers ^ modifiers) & !MOD_SHIFT == 0 && c.modifiers & !modifiers == 0;
        let found = (0..COUNT).filter(|i| fits(&self.bound[*i].0)).max_by_key(|i| (self.bound[*i].0.modifiers, COUNT - i));
        let Some(i) = found else { return (false, None) };
        self.key[i] = vk;
        (true, Some((ALL[i].0, true)))
    }
    /// A controller's buttons as they are now: those that are the map's, and what starts or ends.
    pub fn pad(&mut self, slot: u32, buttons: u32, open: bool) -> (u32, Vec<(Do, bool)>) {
        let was = std::mem::replace(&mut self.was[slot as usize & 7], buttons);
        let (mut mask, mut out) = (0, Vec::new());
        for i in 0..COUNT {
            let b = self.bound[i].1.buttons;
            let full = |held: u32| b != 0 && held & b == b;
            if self.pad[i] == Some(slot) {
                if open && full(buttons) {
                    mask |= b;
                } else {
                    self.pad[i] = None;
                    out.push((ALL[i].0, false));
                }
                continue;
            }
            // B alone always closes the map; and of two that are held whole, the longer one counts.
            let longer = self.bound.iter().any(|o| o.1.buttons != b && o.1.buttons & b == b && buttons & o.1.buttons == o.1.buttons);
            if open && b != PAD_B && full(buttons) && !full(was) && !longer && self.pad[i].is_none() {
                self.pad[i] = Some(slot);
                mask |= b;
                out.push((ALL[i].0, true));
            }
        }
        (mask, out)
    }
    /// The map was closed.
    pub fn let_go(&mut self) {
        (self.key, self.pad) = ([0; COUNT], [None; COUNT]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_the_maps_only_while_it_is_open() {
        let mut k = Keys::default();
        assert_eq!(k.key(VK_UP, true, 0, 0, false), (false, None));
        assert_eq!(k.key(VK_UP, true, 1, 0, true), (false, None), "held since before");
        assert_eq!(k.key(VK_UP, false, 0, 0, true), (false, None));
        assert_eq!(k.key(VK_UP, true, 0, MOD_SHIFT, true), (true, Some((Do::Move(1), true))));
        assert_eq!(k.key(VK_UP, true, 3, 0, true), (true, None), "its repeats too");
        assert_eq!(k.key(VK_UP, false, 0, 0, false), (false, Some((Do::Move(1), false))));
        assert_eq!(k.key(VK_TAB, true, 0, MOD_ALT, true), (false, None), "the desktop's");
        assert_eq!(k.key(VK_ESCAPE, true, 0, 0, true), (false, None));
        assert_eq!(k.key(VK_Q, true, 0, 0, false), (false, None), "closed, Q is the title's");
        assert_eq!(k.key(VK_Q, false, 0, 0, false), (false, None));
        assert_eq!(k.key(VK_Q, true, 0, 0, true), (true, Some((Do::Zoom(0), true))));
        assert_eq!(k.key(VK_E, true, 0, 0, true), (true, Some((Do::Zoom(1), true))));
    }
    #[test]
    fn other_keys_can_be_set() {
        let mut k = Keys::default();
        k.bound[4] = (KeyChord::key(VK_E), PadChord::new(PAD_RIGHT_SHOULDER));
        k.bound[5] = (KeyChord::new(VK_E, MOD_SHIFT), PadChord::new(PAD_RIGHT_SHOULDER | PAD_A));
        k.bound[6] = (KeyChord::UNBOUND, PadChord::new(PAD_B));
        assert_eq!(k.key(VK_Q, true, 0, 0, true).1, None);
        assert_eq!(k.key(VK_TAB, true, 0, 0, true).1, None);
        assert_eq!(k.key(VK_E, true, 0, 0, true).1, Some((Do::Zoom(0), true)));
        k.key(VK_E, false, 0, 0, true);
        assert_eq!(k.key(VK_E, true, 0, MOD_SHIFT, true).1, Some((Do::Zoom(1), true)));
        k.let_go();
        assert_eq!(k.pad(0, PAD_A, false), (0, vec![]));
        assert_eq!(k.pad(0, PAD_A, true), (0, vec![]), "held since before");
        assert_eq!(k.pad(0, 0, true), (0, vec![]));
        let both = PAD_RIGHT_SHOULDER | PAD_A;
        assert_eq!(k.pad(0, both, true), (both, vec![(Do::Zoom(1), true)]));
        assert_eq!(k.pad(1, 0, true), (0, vec![]), "another controller ends nothing");
        assert_eq!(k.pad(0, 0, true), (0, vec![(Do::Zoom(1), false)]));
        assert_eq!(k.pad(0, PAD_B, true), (0, vec![]), "B still closes it");
        k.pad(0, 0, true);
        assert_eq!(k.pad(0, PAD_DPAD_UP, true), (PAD_DPAD_UP, vec![(Do::Move(1), true)]));
        assert_eq!(k.pad(0, PAD_DPAD_UP, false), (0, vec![(Do::Move(1), false)]));
    }
}
