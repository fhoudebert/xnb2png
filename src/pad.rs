//! Les manettes : boutons, gâchettes et sticks, avec les seuils de XNA (GamePad.cs).
use crate::keys::{Grip, Knob};
use crate::physics::Vec2;
use sdl3::gamepad::{Axis, Button, Gamepad};
use sdl3::GamepadSubsystem;

const BUTTONS: [Button; 15] = [
    Button::South, Button::East, Button::West, Button::North, Button::Back, Button::Guide, Button::Start, Button::LeftStick, Button::RightStick,
    Button::LeftShoulder, Button::RightShoulder, Button::DPadUp, Button::DPadDown, Button::DPadLeft, Button::DPadRight,
];
const KNOBS: usize = BUTTONS.len() + 2;
/// GamePadDeadZone.IndependentAxes, et TriggerThreshold.
const LEFT_DEAD: f32 = 7849.0 / 32768.0;
const RIGHT_DEAD: f32 = 8689.0 / 32768.0;
const TRIGGER: f32 = 30.0 / 255.0;
/// Au-delà, le stick choisit une ligne de menu.
const FLICK: f32 = 0.7;
/// Entre deux recherches de manettes, en relevés.
const SEARCH: u32 = 60;

/// Ce qui vient d'être pressé.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tap {
    Knob(Knob),
    /// Le stick de gauche vient de pencher : colonne et ligne.
    Flick(i32, i32),
}

pub struct Pads {
    system: GamepadSubsystem,
    open: Vec<Gamepad>,
    down: [bool; KNOBS],
    lean: (i32, i32),
    wait: u32,
}

fn knob(i: usize) -> Knob {
    match i.checked_sub(BUTTONS.len()) {
        None => Knob::Button(BUTTONS[i]),
        Some(0) => Knob::LeftTrigger,
        Some(_) => Knob::RightTrigger,
    }
}

/// L'axe sans sa zone morte, de -1 à 1.
fn live(value: f32, dead: f32) -> f32 {
    ((value.abs() - dead).max(0.0) / (1.0 - dead)).min(1.0).copysign(value)
}

impl Pads {
    pub fn new(system: GamepadSubsystem) -> Pads {
        Pads { system, open: vec![], down: [false; KNOBS], lean: (0, 0), wait: 1 }
    }

    /// Relève toutes les manettes branchées, une fois par image, après les événements.
    pub fn poll(&mut self) -> Vec<Tap> {
        self.open.retain(Gamepad::connected);
        self.wait = self.wait.checked_sub(1).unwrap_or(SEARCH);
        if self.wait == 0 {
            for id in self.system.gamepads().unwrap_or_default() {
                if !self.open.iter().any(|g| g.id().is_ok_and(|i| i == id)) {
                    match self.system.open(id) {
                        Ok(pad) => {
                            println!("manette : {}", pad.name().unwrap_or_default());
                            self.open.push(pad);
                        }
                        Err(e) => eprintln!("manette : {e}"),
                    }
                }
            }
        }
        let now: [bool; KNOBS] = std::array::from_fn(|i| match knob(i) {
            Knob::Button(button) => self.open.iter().any(|g| g.button(button)),
            Knob::LeftTrigger => self.axis(Axis::TriggerLeft).abs() > TRIGGER,
            Knob::RightTrigger => self.axis(Axis::TriggerRight).abs() > TRIGGER,
        });
        let was = std::mem::replace(&mut self.down, now);
        let mut taps: Vec<Tap> = (0..KNOBS).filter(|&i| now[i] && !was[i]).map(|i| Tap::Knob(knob(i))).collect();
        let stick = self.left();
        let lean = |v: f32| if v.abs() > FLICK { v.signum() as i32 } else { 0 };
        let lean = (lean(stick.0), lean(stick.1));
        let (x, y) = (if lean.0 == self.lean.0 { 0 } else { lean.0 }, if lean.1 == self.lean.1 { 0 } else { lean.1 });
        self.lean = lean;
        taps.extend(((x, y) != (0, 0)).then_some(Tap::Flick(x, y)));
        taps
    }

    /// Celle que l'on pousse le plus l'emporte.
    fn axis(&self, axis: Axis) -> f32 {
        self.open.iter().map(|g| f32::from(g.axis(axis)) / 32768.0).fold(0.0, |a: f32, b| if b.abs() > a.abs() { b } else { a })
    }

    /// Stick de gauche ; vers le bas, y est positif.
    pub fn left(&self) -> Vec2 {
        (live(self.axis(Axis::LeftX), LEFT_DEAD), live(self.axis(Axis::LeftY), LEFT_DEAD))
    }

    pub fn right(&self) -> Vec2 {
        (live(self.axis(Axis::RightX), RIGHT_DEAD), live(self.axis(Axis::RightY), RIGHT_DEAD))
    }

    /// VibrationManager.Vibrate : force de 0 à 1, en secondes. Celles qui ne vibrent pas l'ignorent.
    pub fn rumble(&mut self, force: f32, seconds: f32) {
        // Le jeu laisse la secousse retomber peu à peu ; on la fait plus courte.
        let (force, time) = ((force * 65535.0) as u16, (seconds * 600.0) as u32);
        self.open.iter_mut().for_each(|g| _ = g.set_rumble(force, force, time));
    }

    pub fn holds(&self, grip: Grip) -> bool {
        (0..KNOBS).any(|i| self.down[i] && grip == Grip::Pad(knob(i)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_morte() {
        assert_eq!(live(0.2, LEFT_DEAD), 0.0);
        assert_eq!(live(-1.0, LEFT_DEAD), -1.0);
        assert!((live(0.62, LEFT_DEAD) - 0.5).abs() < 0.01);
    }
}
