//! Piques et lames tournantes des niveaux (TrapSpikeUpdate et TrapBladeUpdate de LevelObjects.cs).
use crate::combat::{Blow, Din};
use crate::crowd::Crowd;
use crate::game::Play;
use crate::noise;
use crate::objects::Class;
use crate::physics::{Polygon, Vec2, STEP};

/// Ressort des piques : il les rentre sans cesse, et les détend d'un coup toutes les 1,5 s.
const SPRING: f32 = 500.0;
const PERIOD: f32 = 1.5;
/// Butées de la glissière, et point où elles repartent, en hauteurs.
const TRAVEL: f32 = 0.9;
const ARMED: f32 = 0.8;
/// CFunc.CharacterOnCollision : dégâts, et vitesse à laquelle elles projettent.
const PRICK: f32 = 10.0;
const LEAP: f32 = 40.0;
/// Une lame ne touche la même personne qu'une fois en deux secondes ; une pique, qu'une fois par contact.
const BLADE_REST: f32 = 2.0;
const SPIKE_REST: f32 = 0.3;

enum Motion {
    Spikes { weight: f32, speed: f32, out: bool, next: f32 },
    /// Vitesse de rotation (rad/s), dégâts ; `upper` : le tranchant est la moitié haute de l'image.
    Blade { spin: f32, damage: f32, upper: bool },
}

pub struct Hazard {
    /// Entité, pour déplacer son image.
    pub id: i32,
    start: Vec2,
    size: Vec2,
    pub rotation: f32,
    /// Écart à la position de départ, le long de la glissière : négatif, sorties.
    pub offset: f32,
    motion: Motion,
    time: f32,
    /// Qui a été touché, et quand on pourra l'être de nouveau.
    struck: Vec<(usize, f32)>,
}

impl Hazard {
    pub fn read(class: &Class, classfile: &str, id: i32, start: Vec2, size: Vec2, rotation: f32) -> Option<Hazard> {
        let n = |name, default| class.number(name).unwrap_or(default);
        let motion = match class.kind() {
            "SPIKES" => Motion::Spikes { weight: (size.0 * size.1 * n("Density", 0.45)).max(0.1), speed: 0.0, out: false, next: 0.0 },
            // TrapSpinSpeed / 50 par pas.
            "TRAPBLADE" => Motion::Blade { spin: n("TrapSpinSpeed", 0.0) / 50.0 / STEP, damage: n("TrapDamage", 0.0), upper: classfile.contains("trap-blade02") },
            _ => return None,
        };
        Some(Hazard { id, start, size, rotation, offset: 0.0, motion, time: 0.0, struck: vec![] })
    }

    /// Une lame passe devant ; les piques, sous le décor.
    pub fn turns(&self) -> bool {
        matches!(self.motion, Motion::Blade { .. })
    }

    /// Centre du moment, en unités.
    pub fn center(&self) -> Vec2 {
        let (s, c) = self.rotation.sin_cos();
        if self.turns() { self.start } else { (self.start.0 - s * self.offset, self.start.1 + c * self.offset) }
    }

    /// Partie enfouie de la course des piques, que le sol doit cacher.
    pub fn slot(&self) -> Option<Polygon> {
        let (w, h) = self.size;
        let (s, c) = self.rotation.sin_cos();
        let down = h * (TRAVEL + 0.5) / 2.0;
        Polygon::rectangle((self.start.0 - s * down, self.start.1 + c * down), (w, down * 2.0), self.rotation).filter(|_| !self.turns())
    }

    /// Un pas de 1/60 s.
    pub fn step(&mut self) {
        self.time += STEP;
        let time = self.time;
        self.struck.retain(|(_, until)| *until > time);
        match &mut self.motion {
            Motion::Blade { spin, .. } => self.rotation = (self.rotation + *spin * STEP) % std::f32::consts::TAU,
            Motion::Spikes { weight, speed, out, next } => {
                let (h, pull) = (self.size.1, SPRING / *weight * STEP);
                if *out && self.offset > h * ARMED {
                    // Détente : -500000 pendant un pas les jette contre la butée.
                    (*out, *next, *speed) = (false, time + PERIOD, -1000.0 * pull);
                } else if !*out && *next < time {
                    *out = true;
                    noise::cue("FX_FloorSpikes", self.start);
                } else {
                    *speed += pull;
                }
                *speed *= 1.0 - STEP;
                let wanted = self.offset + *speed * STEP;
                self.offset = wanted.clamp(-h * TRAVEL, h * TRAVEL);
                if self.offset != wanted {
                    *speed = 0.0;
                }
            }
        }
    }

    /// Ce qui blesse, à cet instant.
    pub fn zone(&self) -> Option<Polygon> {
        let (w, h) = self.size;
        let (center, (s, c)) = (self.center(), self.rotation.sin_cos());
        let place = |list: [Vec2; 4]| Polygon::new(list.iter().map(|(x, y)| (center.0 + x * c - y * s, center.1 + x * s + y * c)).collect());
        match self.motion {
            Motion::Spikes { .. } => Polygon::rectangle(center, self.size, self.rotation),
            // Engine.cs : un trapèze, du moyeu au tranchant.
            Motion::Blade { upper, .. } => {
                let (x, y) = (w / 2.0, h / 2.0 * 0.9);
                let (near, far) = (x * 0.2, x * 0.9);
                place(if upper { [(-near, -y), (near, -y), (far, 0.0), (-far, 0.0)] } else { [(-near, 0.0), (near, 0.0), (far, y), (-far, y)] })
            }
        }
    }

    fn rested(&self, who: usize) -> bool {
        !self.struck.iter().any(|(w, _)| *w == who)
    }
}

/// Blesse ceux que touchent les pièges pendant ce pas.
pub fn strike(hazards: &mut [Hazard], mut play: Option<&mut Play>, mut crowd: Option<&mut Crowd>) {
    for h in hazards {
        let Some(zone) = h.zone() else { continue };
        let center = h.center();
        let (s, c) = h.rotation.sin_cos();
        // Les piques projettent vers leur pointe, sans souci de l'armure.
        let (damage, leap, rest) = match h.motion {
            Motion::Spikes { .. } => (PRICK, Some((s * LEAP, -c * LEAP)), SPIKE_REST),
            Motion::Blade { damage, .. } => (damage, None, BLADE_REST),
        };
        let blow = |at: Vec2, victim: Vec2| {
            let (dx, dy) = (victim.0 - center.0, victim.1 - center.1);
            let length = dx.hypot(dy).max(0.1);
            Blow { damage, point: at, head: false, way: (dx / length, dy / length), behind: 1.0, shield_damage: 1.0, interrupts: true, fire: false, pierces: leap.is_some(), godsbane: false, glint: 0.0, din: Din::default() }
        };
        let reach = h.size.0.hypot(h.size.1) / 2.0;
        let mut hit = Vec::new();
        if let Some(play) = play.as_deref_mut().filter(|_| h.rested(usize::MAX)) {
            if play.mauled(&zone, center, reach, blow, leap) {
                hit.push(usize::MAX);
            }
        }
        if let Some(crowd) = crowd.as_deref_mut() {
            hit.extend(crowd.mauled(&zone, center, reach, blow, leap, |i| h.rested(i)));
        }
        let until = h.time + rest;
        h.struck.extend(hit.into_iter().map(|who| (who, until)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spikes() -> Hazard {
        Hazard { id: 1, start: (0.0, 0.0), size: (2.5, 3.0), rotation: 0.0, offset: 0.0, motion: Motion::Spikes { weight: 3.4, speed: 0.0, out: false, next: 0.0 }, time: 0.0, struck: vec![] }
    }

    #[test]
    fn piques_toutes_les_secondes_et_demie() {
        let mut h = spikes();
        let mut outs = Vec::new();
        for i in 0..600 {
            let before = h.offset;
            h.step();
            if h.offset < -2.6 && before > 0.0 {
                outs.push(i as f32 * STEP);
            }
        }
        assert!(outs.len() >= 5 && outs.windows(2).all(|w| (w[1] - w[0] - PERIOD).abs() < 0.06), "{outs:?}");
        // Sorties moins d'une demi-seconde : le reste du temps, elles sont dans le sol.
        let out = (0..600).filter(|_| {
            h.step();
            h.offset < 0.0
        }).count();
        assert!((60..180).contains(&out), "{out}");
    }

    #[test]
    fn lame_qui_tourne() {
        let mut h = Hazard { size: (8.0, 34.0), motion: Motion::Blade { spin: 3.6, damage: 75.0, upper: false }, ..spikes() };
        let point = |x: f32, y: f32| Polygon::rectangle((x, y), (0.2, 0.2), 0.0).unwrap();
        // Le tranchant est en bas au départ, en haut un demi-tour plus tard.
        assert!(h.zone().unwrap().overlaps(&point(0.0, 14.0)) && !h.zone().unwrap().overlaps(&point(0.0, -14.0)));
        for _ in 0..52 {
            h.step();
        }
        assert!(h.zone().unwrap().overlaps(&point(0.0, -14.0)) && h.center() == (0.0, 0.0));
    }
}
