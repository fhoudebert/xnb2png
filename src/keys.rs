//! Touches, boutons de la souris et de la manette, et ce qu'ils commandent (Keybind.cs, ScreenManager.DefaultKeys).
use crate::langue::tr;
use sdl3::gamepad::Button;
use sdl3::keyboard::{Keycode, Mod, Scancode};
use sdl3::mouse::MouseButton;

/// Ce que le joueur sait faire.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verb {
    Attack,
    Shield,
    Throw,
    Interact,
    Look,
    Walk,
    Craft,
    Armor,
    Journal,
    QuickSave,
    QuickLoad,
    Up,
    Down,
    Left,
    Right,
    Jump,
    Roll,
    Nectar,
    PrevItem,
    NextItem,
    NextKind,
    PrevKind,
    Melee,
    Missile,
    Bomb,
    Item,
    Offhand,
}

pub const COUNT: usize = Verb::Offhand as usize + 1;

/// KeySection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Main,
    Movement,
    Inventory,
}

/// Un bouton de manette ; les gâchettes en sont, une fois pressées.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Knob {
    Button(Button),
    LeftTrigger,
    RightTrigger,
}

/// Ce que l'on presse, tourne ou clique.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grip {
    Key(Scancode),
    Mouse(MouseButton),
    /// Molette, vers le haut ou vers le bas.
    Wheel(bool),
    Pad(Knob),
}

use Grip::{Key, Mouse, Wheel};
use Section::{Inventory, Main, Movement};

const fn pad(button: Button) -> Option<Grip> {
    Some(Grip::Pad(Knob::Button(button)))
}

/// Chaque verbe, sa page, sa touche, sa touche de rechange et son bouton d'origine.
/// Écarts : Walk, Armor et Journal sont propres au portage, et prennent des boutons que le jeu laisse à ses cartes.
const ROWS: [(Verb, Section, Option<Grip>, Option<Scancode>, Option<Grip>); COUNT] = [
    (Verb::Attack, Main, Some(Mouse(MouseButton::Left)), Some(Scancode::J), Some(Grip::Pad(Knob::RightTrigger))),
    (Verb::Shield, Main, Some(Mouse(MouseButton::Right)), Some(Scancode::K), Some(Grip::Pad(Knob::LeftTrigger))),
    (Verb::Throw, Main, Some(Mouse(MouseButton::Middle)), Some(Scancode::I), pad(Button::RightShoulder)),
    (Verb::Interact, Main, Some(Key(Scancode::E)), None, pad(Button::West)),
    (Verb::Look, Main, Some(Key(Scancode::LShift)), Some(Scancode::RShift), pad(Button::RightStick)),
    (Verb::Walk, Main, Some(Key(Scancode::Z)), None, None),
    (Verb::Craft, Main, Some(Key(Scancode::C)), None, pad(Button::Back)),
    (Verb::Armor, Main, Some(Key(Scancode::V)), None, pad(Button::LeftStick)),
    (Verb::Journal, Main, Some(Key(Scancode::N)), None, pad(Button::DPadLeft)),
    (Verb::QuickSave, Main, Some(Key(Scancode::F5)), None, None),
    (Verb::QuickLoad, Main, Some(Key(Scancode::F9)), None, None),
    (Verb::Up, Movement, Some(Key(Scancode::W)), Some(Scancode::Up), None),
    (Verb::Down, Movement, Some(Key(Scancode::S)), Some(Scancode::Down), None),
    (Verb::Left, Movement, Some(Key(Scancode::A)), Some(Scancode::Left), None),
    (Verb::Right, Movement, Some(Key(Scancode::D)), Some(Scancode::Right), None),
    (Verb::Jump, Movement, Some(Key(Scancode::Space)), None, pad(Button::South)),
    (Verb::Roll, Movement, Some(Key(Scancode::LCtrl)), Some(Scancode::RCtrl), pad(Button::East)),
    (Verb::Nectar, Inventory, Some(Key(Scancode::F)), None, pad(Button::North)),
    (Verb::PrevItem, Inventory, Some(Wheel(true)), None, pad(Button::DPadUp)),
    (Verb::NextItem, Inventory, Some(Wheel(false)), None, pad(Button::DPadDown)),
    (Verb::NextKind, Inventory, None, None, pad(Button::DPadRight)),
    (Verb::PrevKind, Inventory, None, None, None),
    (Verb::Melee, Inventory, Some(Key(Scancode::_1)), None, None),
    (Verb::Missile, Inventory, Some(Key(Scancode::_2)), None, None),
    (Verb::Bomb, Inventory, Some(Key(Scancode::_3)), None, None),
    (Verb::Item, Inventory, Some(Key(Scancode::_4)), None, None),
    (Verb::Offhand, Inventory, Some(Key(Scancode::Q)), None, pad(Button::LeftShoulder)),
];

/// GameConfig.KeyBinds : pour chaque verbe, sa touche (ou son bouton de souris) et son bouton de manette.
#[derive(Clone, PartialEq, Debug)]
pub struct Keys {
    hand: [Option<Grip>; COUNT],
    pad: [Option<Grip>; COUNT],
}

impl Default for Keys {
    fn default() -> Self {
        Keys { hand: ROWS.map(|r| r.2), pad: ROWS.map(|r| r.4) }
    }
}

impl Keys {
    /// Les verbes d'une page ; à la manette, le stick qui dirige ne se change pas.
    pub fn section(section: Section, pad: bool) -> impl Iterator<Item = Verb> {
        let steers = |v: Verb| matches!(v, Verb::Up | Verb::Down | Verb::Left | Verb::Right | Verb::Walk);
        ROWS.iter().filter(move |r| r.1 == section && !(pad && steers(r.0))).map(|r| r.0)
    }

    pub fn of(&self, verb: Verb, pad: bool) -> Option<Grip> {
        if pad { self.pad[verb as usize] } else { self.hand[verb as usize] }
    }

    /// Ce verbe passe à cette prise ; celui qui l'avait reçoit l'ancienne en échange.
    pub fn bind(&mut self, verb: Verb, grip: Grip) {
        let list = if matches!(grip, Grip::Pad(_)) { &mut self.pad } else { &mut self.hand };
        let old = list[verb as usize];
        if let Some(other) = list.iter_mut().find(|g| **g == Some(grip)) {
            *other = old;
        }
        list[verb as usize] = Some(grip);
    }

    /// La touche de rechange d'un verbe, tant qu'aucun autre ne l'a prise.
    fn spare(&self, verb: Verb) -> Option<Grip> {
        ROWS[verb as usize].3.map(Key).filter(|g| !self.hand.contains(&Some(*g)))
    }

    /// Ce que commande cette prise.
    pub fn verb(&self, grip: Grip) -> Option<Verb> {
        ROWS.iter().map(|r| r.0).find(|v| [self.of(*v, false), self.of(*v, true), self.spare(*v)].contains(&Some(grip)))
    }

    /// Tient-on ce verbe ? `down` dit si une prise est enfoncée.
    pub fn held(&self, verb: Verb, down: impl Fn(Grip) -> bool) -> bool {
        [self.of(verb, false), self.of(verb, true), self.spare(verb)].into_iter().flatten().any(down)
    }

    /// Ce qui diffère de l'origine, une ligne par verbe.
    pub fn write(&self) -> String {
        let origin = Keys::default();
        let mut text = String::new();
        for (verb, ..) in &ROWS {
            for (word, pad) in [("touche", false), ("bouton", true)] {
                let grip = self.of(*verb, pad);
                if grip != origin.of(*verb, pad) {
                    text += &format!("{word} {verb:?} {}\n", grip.map_or_else(|| "rien".to_string(), Grip::write));
                }
            }
        }
        text
    }

    /// Une ligne de `write`, sans son premier mot. Illisible, elle ne change rien.
    pub fn read(&mut self, pad: bool, text: &str) {
        let Some((name, value)) = text.split_once(' ') else { return };
        let Some((verb, ..)) = ROWS.iter().find(|r| format!("{:?}", r.0) == name) else { return };
        let grip = Grip::read(value);
        if value == "rien" || grip.is_some_and(|g| matches!(g, Grip::Pad(_)) == pad) {
            (if pad { &mut self.pad } else { &mut self.hand })[*verb as usize] = grip;
        }
    }
}

const BUTTONS: [(MouseButton, &str); 5] = [(MouseButton::Left, "Left Click"), (MouseButton::Right, "Right Click"), (MouseButton::Middle, "Middle Click"), (MouseButton::X1, "Button 4"), (MouseButton::X2, "Button 5")];

impl Grip {
    fn write(self) -> String {
        match self {
            Key(key) => format!("clavier {}", key.name()),
            Mouse(button) => format!("souris {}", button as u8),
            Wheel(up) => format!("molette {up}"),
            Grip::Pad(Knob::Button(button)) => format!("manette {}", button.string()),
            Grip::Pad(knob) => format!("gachette {}", knob == Knob::RightTrigger),
        }
    }

    fn read(text: &str) -> Option<Grip> {
        let (kind, value) = text.split_once(' ')?;
        match kind {
            "clavier" => Scancode::from_name(value).map(Key),
            "souris" => BUTTONS.iter().map(|b| b.0).find(|b| (*b as u8).to_string() == value).map(Mouse),
            "molette" => value.parse().ok().map(Wheel),
            "manette" => Button::from_string(value).map(|b| Grip::Pad(Knob::Button(b))),
            "gachette" => value.parse().ok().map(|right: bool| Grip::Pad(if right { Knob::RightTrigger } else { Knob::LeftTrigger })),
            _ => None,
        }
    }

    /// KeyToString : le nom affiché, selon la disposition du clavier.
    pub fn label(self) -> String {
        tr(&self.name()).to_string()
    }

    fn name(self) -> String {
        match self {
            Key(key) => {
                // Sur un clavier français, les chiffres gardent leur nom.
                let digits = Scancode::_1 as i32..=Scancode::_0 as i32;
                let name = Keycode::from_scancode(key, Mod::empty(), false).map(|k| k.name()).filter(|n| !n.is_empty() && !digits.contains(&(key as i32)));
                name.unwrap_or_else(|| key.name().to_string())
            }
            Mouse(button) => BUTTONS.iter().find(|b| b.0 == button).map_or("?", |b| b.1).to_string(),
            Wheel(up) => if up { "Wheel Up" } else { "Wheel Down" }.to_string(),
            Grip::Pad(knob) => knob.label().to_string(),
        }
    }
}

impl Knob {
    fn label(self) -> &'static str {
        match self {
            Knob::LeftTrigger => "LT",
            Knob::RightTrigger => "RT",
            Knob::Button(button) => match button {
                Button::South => "A",
                Button::East => "B",
                Button::West => "X",
                Button::North => "Y",
                Button::LeftShoulder => "LB",
                Button::RightShoulder => "RB",
                Button::LeftStick => "LS",
                Button::RightStick => "RS",
                Button::Back => "Back",
                Button::Start => "Start",
                Button::Guide => "Guide",
                Button::DPadUp => "Pad Up",
                Button::DPadDown => "Pad Down",
                Button::DPadLeft => "Pad Left",
                Button::DPadRight => "Pad Right",
                _ => "Extra",
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rangs_et_rechanges() {
        assert!(ROWS.iter().enumerate().all(|(i, r)| r.0 as usize == i));
        let mut keys = Keys::default();
        assert_eq!(keys.verb(Key(Scancode::J)), Some(Verb::Attack));
        assert!(keys.held(Verb::Left, |g| g == Key(Scancode::Left)));
        // J devient l'interaction : il n'attaque plus, et rien n'a pris E.
        keys.bind(Verb::Interact, Key(Scancode::J));
        assert_eq!((keys.verb(Key(Scancode::J)), keys.verb(Key(Scancode::E))), (Some(Verb::Interact), None));
        // Prendre la touche d'un autre échange les deux.
        keys.bind(Verb::Jump, Key(Scancode::W));
        assert_eq!((keys.of(Verb::Jump, false), keys.of(Verb::Up, false)), (Some(Key(Scancode::W)), Some(Key(Scancode::Space))));
    }

    #[test]
    fn aller_et_retour() {
        let mut keys = Keys::default();
        assert_eq!(keys.write(), "");
        keys.bind(Verb::Look, Key(Scancode::RCtrl));
        keys.bind(Verb::Attack, Mouse(MouseButton::X1));
        keys.bind(Verb::Melee, Wheel(true));
        keys.bind(Verb::Throw, Grip::Pad(Knob::LeftTrigger));
        keys.bind(Verb::Journal, Grip::Pad(Knob::Button(Button::Guide)));
        let mut back = Keys::default();
        for line in keys.write().lines() {
            let (word, rest) = line.split_once(' ').unwrap();
            back.read(word == "bouton", rest);
        }
        assert_eq!(back, keys);
        back.read(false, "Jump clavier Inexistante");
        back.read(true, "Jump clavier A");
        back.read(false, "Voler clavier A");
        assert_eq!(back, keys);
    }
}
