//! Sentinelles (Sentry.cs) : elles s'ouvrent, visent, tirent, et tombent en morceaux.
use crate::anim::Pose;
use crate::combat::{Moves, Stance};
use crate::level::UNIT;
use crate::loot::Dice;
use crate::physics::{support, Solid, Vec2, GRAVITY, STEP};
use crate::player::Player;
use crate::scene::Frame;
use std::f32::consts::PI;

/// FindCharacterTimeLost : elle reste ouverte ce temps-là après avoir perdu sa cible.
const MEMORY: f32 = 2.5;
/// LastFire : délai entre deux charges, et AINextDelayFire entre deux hésitations.
const PAUSE: f32 = 0.5;
const HESITATION: f32 = 0.15;
/// Hors de vue, et hors de portée des coups.
const HIDDEN: f32 = 1e6;
/// PlayerRange : une sentinelle du joueur ne s'occupe que de ce qui l'approche.
pub const ESCORT: f32 = 35.0;
/// ControlsFunc : pas plus de quatre compagnons.
pub const MOST: usize = 4;

/// Ce qui change d'une sentinelle à l'autre.
#[derive(Clone, Copy)]
pub struct Model {
    /// Rotation du corps : au plafond, un demi-tour.
    pub rotation: f32,
    /// Distance de détection, puis de tir.
    pub sight: f32,
    pub reach: f32,
    /// Charges complètes par seconde d'animation.
    pub pace: f32,
    /// AIDelayFireProb : chance de tirer à chaque hésitation.
    pub nerve: f32,
}

pub struct Turret {
    model: Model,
    /// Part ouverte, de 0 à 1, et si elle s'ouvre.
    open: f32,
    opening: bool,
    /// Angle du canon dans le monde, mesuré comme atan(dy / dx).
    aim: f32,
    /// Dernière cible vue, et depuis quand.
    target: Option<Vec2>,
    unseen: f32,
    charge: f32,
    wait: f32,
    release: f32,
    dice: Dice,
    /// Vitesse et rotation de chaque pièce, une fois brisée.
    wreck: Option<Vec<(Vec2, f32)>>,
}

impl Turret {
    pub fn new(model: Model, seed: i32) -> Self {
        Turret { model, open: 0.0, opening: false, aim: 0.0, target: None, unseen: 0.0, charge: 0.0, wait: 0.0, release: 0.0, dice: Dice::new(seed.unsigned_abs().into()), wreck: None }
    }

    /// Un mobile la fait tourner avec lui.
    pub fn turn(&mut self, rotation: f32) {
        self.model.rotation = rotation;
    }

    /// Un pas : `seen` est la cible en vue. Vrai si elle tire.
    pub fn watch(&mut self, at: Vec2, seen: Option<Vec2>, moves: Moves) -> bool {
        self.unseen += STEP;
        if seen.is_some() {
            (self.target, self.unseen) = (seen, 0.0);
        } else if self.unseen > MEMORY {
            self.target = None;
        }
        let time = |name: &str| moves.find(name).map_or(0.3, |i| moves.anims[i].duration()).max(STEP);
        if self.open <= 0.0 || self.open >= 1.0 {
            self.opening = self.target.is_some();
        }
        // « + 0,1 » : le temps de la transition.
        let step = if self.opening { STEP / (time("open") + 0.1) } else { -STEP / (time("close") + 0.1) };
        self.open = (self.open + step).clamp(0.0, 1.0);
        (self.wait, self.release) = (self.wait - STEP, self.release - STEP);
        let Some(target) = self.target.filter(|_| self.open >= 1.0) else {
            self.charge = 0.0;
            return false;
        };
        let (dx, dy) = (target.0 - at.0, target.1 - at.1);
        self.aim = if dx.abs() > 1e-3 { (dy / dx).atan() } else { PI / 2.0 * dy.signum() };
        let distance = dx.hypot(dy);
        if self.charge == 0.0 && (self.wait > 0.0 || distance > self.model.reach * 2.0) {
            return false;
        }
        if self.charge < 1.0 {
            self.charge = (self.charge + STEP * self.model.pace / time("throw-charge")).min(1.0);
            if self.charge >= 1.0 {
                self.wait = 0.0;
            }
            return false;
        }
        if self.wait > 0.0 || distance > self.model.reach || seen.is_none() {
            return false;
        }
        if self.dice.roll() > self.model.nerve {
            self.wait = HESITATION;
            return false;
        }
        (self.charge, self.wait, self.release) = (0.0, PAUSE, time("throw-release"));
        true
    }

    pub fn target(&self) -> Option<Vec2> {
        self.target
    }

    /// Elle est tournée vers sa cible, ou reste comme elle était.
    pub fn facing_left(&self, at: Vec2, now: bool) -> bool {
        self.target.filter(|_| self.open >= 1.0).map_or(now, |t| t.0 < at.0)
    }

    /// SentryAnimation : l'animation du moment, puis l'angle de la couronne.
    pub fn stance<'a>(&self, animation: &mut Player<'a>, moves: Moves<'a>, facing_left: bool) -> Stance<'a> {
        let (name, blend, speed) = if self.open <= 0.0 {
            ("idle-closed", 0.1, 1.0)
        } else if self.open < 1.0 {
            (if self.opening { "open" } else { "close" }, 0.1, 1.0)
        } else if self.charge > 0.0 {
            ("throw-charge", 0.0, self.model.pace)
        } else if self.release > 0.0 {
            ("throw-release", 0.0, 1.0)
        } else {
            ("idle-open", 0.1, 1.0)
        };
        if let Some(next) = moves.find(name) {
            animation.transition_to(next, blend);
        }
        let (anim, k, mut local) = animation.update_at(STEP, speed);
        let way = if facing_left { -1.0 } else { 1.0 };
        if let Some(ring) = anim.keyframes[k].bones.iter().position(|b| b.name == "ring") {
            // Fermée, la couronne garde l'angle de l'animation.
            let free = if self.open >= 1.0 { 1.0 } else { 0.0 };
            local[ring].rotation += free * way * (self.aim - self.model.rotation);
        }
        let mut poses: Vec<Pose> = anim.world(k, &local).into_iter().map(|p| turned(p, way * self.model.rotation)).collect();
        if self.open <= 0.0 && !animation.transitioning() {
            // Refermée, sa mécanique est dans le sol, que le décor ne couvre pas toujours.
            for (pose, bone) in poses.iter_mut().zip(&anim.keyframes[k].bones) {
                if !(bone.name.starts_with("base") || bone.name == "lid") {
                    pose.x = HIDDEN;
                }
            }
        }
        Stance { main: Frame { anim, k, poses }, blend: None }
    }

    /// Détruite, chaque pièce part de son côté et tombe au sol.
    pub fn scatter(&mut self, stance: &mut Stance, at: Vec2, facing_left: bool, solids: &[Solid]) {
        let way = if facing_left { -1.0 } else { 1.0 };
        let poses = &mut stance.main.poses;
        let dice = &mut self.dice;
        let wreck = self.wreck.get_or_insert_with(|| poses.iter().map(|_| (((dice.roll() * 2.0 - 1.0) * 14.0, -dice.roll() * 16.0), (dice.roll() * 2.0 - 1.0) * 8.0)).collect());
        for (pose, (velocity, spin)) in poses.iter_mut().zip(wreck) {
            if *velocity == (0.0, 0.0) || pose.x == HIDDEN {
                continue;
            }
            velocity.1 += GRAVITY * STEP;
            let (x, y) = (at.0 + pose.x * way / UNIT, at.1 + pose.y / UNIT);
            let fall = velocity.1 * STEP;
            if let Some(floor) = support(solids, x, y - 0.3, y + fall + 0.4).filter(|_| velocity.1 > 0.0) {
                pose.y = (floor - 0.4 - at.1) * UNIT;
                // Un rebond, puis plus rien.
                (*velocity, *spin) = if velocity.1 > 12.0 { ((velocity.0 * 0.5, -velocity.1 * 0.25), *spin * 0.5) } else { ((0.0, 0.0), 0.0) };
                continue;
            }
            pose.x += velocity.0 * STEP * UNIT * way;
            pose.y += fall * UNIT;
            pose.rotation += *spin * STEP;
        }
    }
}

/// Une pose tournée autour du centre du corps.
fn turned(p: Pose, angle: f32) -> Pose {
    let (s, c) = angle.sin_cos();
    Pose { x: p.x * c - p.y * s, y: p.x * s + p.y * c, rotation: p.rotation + angle }
}

/// Animations dont une sentinelle a besoin.
pub const ANIMATIONS: [&str; 6] = ["idle-closed", "idle-open", "open", "close", "throw-charge", "throw-release"];
/// CharacterClassProperties.HipOffset.
pub const HIP_OFFSET: (f32, f32) = (0.0, 55.0);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{Animation, Bone, Keyframe};

    fn animations() -> Vec<Animation> {
        let key = |frame| Keyframe { frame, trigger: String::new(), flip_v: false, flip_h: false, bones: vec![Bone { name: "ring".into(), hidden: false, parent: -1, texture: 0, x: 10.0, y: 0.0, rotation: 0.0, flip_h: false, flip_v: false }] };
        ANIMATIONS.iter().map(|n| Animation { frame_rate: 10, loop_frame: -1, textures: vec![], keyframes: if n.starts_with("idle") { vec![key(0)] } else { vec![key(0), key(3)] } }).collect()
    }

    const MODEL: Model = Model { rotation: 0.0, sight: 60.0, reach: 50.0, pace: 0.5, nerve: 1.0 };

    /// Instants des tirs sur une cible vue pendant `seen` secondes.
    fn fires(turret: &mut Turret, moves: Moves, seen: f32, total: f32) -> Vec<f32> {
        (0..(total / STEP) as usize).map(|i| i as f32 * STEP).filter(|t| turret.watch((0.0, 0.0), (*t < seen).then_some((20.0, 0.0)), moves)).collect()
    }

    #[test]
    fn ouvre_charge_tire_puis_referme() {
        let anims = animations();
        let moves = Moves { anims: &anims, names: &ANIMATIONS };
        let mut t = Turret::new(MODEL, 1);
        let shots = fires(&mut t, moves, 4.0, 10.0);
        // 0,4 s d'ouverture, 0,6 s de charge, puis un tir toutes les 1,1 s, tant qu'elle voit.
        assert!((shots[0] - 1.0).abs() < 0.08 && (shots[1] - shots[0] - 1.1).abs() < 0.08, "{shots:?}");
        assert!(shots.iter().all(|s| *s <= 4.0) && shots.len() == 3, "{shots:?}");
        assert!(t.open == 0.0 && t.target.is_none());
    }

    #[test]
    fn vise_du_plafond() {
        let anims = animations();
        let moves = Moves { anims: &anims, names: &ANIMATIONS };
        // Cible en bas à gauche, à 45 degrés, sentinelle au plafond.
        let mut t = Turret::new(Model { rotation: PI, ..MODEL }, 1);
        for _ in 0..60 {
            t.watch((0.0, 0.0), Some((-10.0, 10.0)), moves);
        }
        assert!(t.facing_left((0.0, 0.0), false));
        let mut player = Player::new(&anims, 0);
        let mut pose = Pose { x: 0.0, y: 0.0, rotation: 0.0 };
        for _ in 0..30 {
            pose = t.stance(&mut player, moves, true).main.poses[0];
        }
        // Le miroir retourne x : le canon (1, 0) tourné doit donner (-1, 1).
        let (s, c) = pose.rotation.sin_cos();
        assert!((-c + 0.7071).abs() < 1e-3 && (s - 0.7071).abs() < 1e-3, "{c} {s}");
        assert!((pose.x + 10.0).abs() < 1e-3);
    }
}
