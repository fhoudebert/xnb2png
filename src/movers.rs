//! Ce qui bouge dans le décor : roues, anneaux, plateformes et monte-charge (SpinnerUpdate, RingUpdate,
//! MoverUpdate, MoverSinUpdate, ElevatorUpdate et ObjectTransformUpdate de LevelObjects.cs).
//!
//! Un mobile a une position et un angle ; ce qu'il entraîne (TransformWith) garde sa place par rapport à lui.
//! Ce module ne connaît que ces nombres : le niveau déplace images et solides.
use crate::physics::{Vec2, STEP};

/// Point d'arrêt (Editor\waypoint_elevator).
#[derive(Clone, Debug)]
pub struct Stop {
    pub id: i32,
    pub at: Vec2,
    pub links: Vec<i32>,
    pub tag: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Motion {
    /// SPINNER et RING : SpinRotation radians par pas.
    Spin,
    /// MOVER : d'un point à l'autre, SpinRotation unités par pas.
    Glide,
    /// MoverSin : va-et-vient vertical.
    Sway,
    /// ELEVATOR : il attend qu'on l'appelle.
    Lift,
    /// Transformer : seul un scénario le déplace.
    Still,
}

/// Vitesse d'un monte-charge, et distance au-delà de laquelle le jeu ne l'affiche plus.
const LIFT_SPEED: f32 = 20.0;
const VIEW: f32 = 55.0;
/// Un étage est au moins à cette distance du plateau.
const FLOOR: f32 = 4.0;

#[derive(Clone, Debug)]
pub struct Rig {
    /// Il grondait au pas précédent.
    pub roared: bool,
    pub id: i32,
    pub tag: Option<String>,
    pub motion: Motion,
    pub on: bool,
    pub sealed: bool,
    /// SpinRotation.
    speed: f32,
    start: (Vec2, f32, bool),
    pub at: Vec2,
    pub angle: f32,
    /// CurrentWaypoint et GoalWaypoint, par rang dans la liste des points.
    here: Option<usize>,
    goal: Option<usize>,
    velocity: f32,
    time: f32,
    /// Où ses charges ont été mises la dernière fois.
    shown: (Vec2, f32),
}

fn distance(a: Vec2, b: Vec2) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Le point le plus proche parmi ceux que `keep` retient.
fn nearest(stops: &[Stop], at: Vec2, keep: impl Fn(&Stop) -> bool) -> Option<usize> {
    (0..stops.len()).filter(|&i| keep(&stops[i])).min_by(|&a, &b| distance(stops[a].at, at).total_cmp(&distance(stops[b].at, at)))
}

fn linked(stops: &[Stop], id: i32) -> Option<usize> {
    stops.iter().position(|s| s.id == id)
}

impl Rig {
    pub fn new(id: i32, tag: Option<String>, motion: Motion, on: bool, at: Vec2, angle: f32, speed: f32) -> Rig {
        Rig { roared: false, id, tag, motion, on, sealed: false, speed, start: (at, angle, on), at, angle, here: None, goal: None, velocity: 0.0, time: 0.0, shown: (at, angle) }
    }

    /// Un pas de 1/60 s. `player` : sa position, qu'un monte-charge lointain rejoint.
    pub fn step(&mut self, stops: &[Stop], player: Option<Vec2>) {
        // Un va-et-vient part de sa place quand on l'éveille.
        self.time = if self.motion == Motion::Sway && !self.on { 0.0 } else { self.time + STEP };
        match self.motion {
            Motion::Spin if self.on => self.angle += self.speed,
            Motion::Sway if self.on => self.at.1 = self.start.0 .1 + (self.time * 2.0).sin() * self.speed * self.speed,
            Motion::Glide if self.on && self.speed != 0.0 => self.glide(stops),
            Motion::Lift if !self.sealed => self.lift(stops, player),
            _ => {}
        }
    }

    fn glide(&mut self, stops: &[Stop]) {
        let Some(here) = self.here else {
            // Les points de même étiquette d'abord, sinon tous.
            let same = nearest(stops, self.at, |s| s.tag.is_some() && s.tag == self.tag);
            self.here = same.or_else(|| nearest(stops, self.at, |_| true));
            self.goal = self.here.and_then(|h| stops[h].links.first()).and_then(|l| linked(stops, *l));
            return;
        };
        let Some(goal) = self.goal else { return };
        let (to, far) = (stops[goal].at, distance(stops[goal].at, self.at));
        if far > 2.0 {
            self.at.0 += self.speed * (to.0 - self.at.0) / far;
            self.at.1 += self.speed * (to.1 - self.at.1) / far;
            return;
        }
        // Sans revenir sur ses pas, si un autre chemin s'offre.
        let links = &stops[goal].links;
        let next = links.first().filter(|l| **l != stops[here].id || links.len() == 1).or(links.get(1));
        (self.here, self.goal) = (Some(goal), next.and_then(|l| linked(stops, *l)).or(Some(goal)));
    }

    fn lift(&mut self, stops: &[Stop], player: Option<Vec2>) {
        if self.here.is_none() {
            self.here = nearest(stops, self.at, |_| true);
        }
        let Some(here) = self.here else { return };
        if let Some(player) = player.filter(|p| distance(*p, self.at) > VIEW) {
            // Hors de vue, il rejoint l'étage du joueur ; si cet étage est visible, on le voit arriver.
            let near = nearest(stops, player, |s| s.tag == self.tag).unwrap_or(here);
            self.here = Some(near);
            if distance(stops[near].at, player) > VIEW {
                (self.at.1, self.goal) = (stops[near].at.1, None);
            } else {
                self.goal = Some(near);
            }
        }
        if let Some(goal) = self.goal {
            let gap = stops[goal].at.1 - self.at.1;
            if gap.abs() > 2.0 {
                self.velocity = LIFT_SPEED * gap.signum();
            } else {
                (self.here, self.goal) = (Some(goal), None);
            }
        } else {
            self.velocity = if self.velocity.abs() < 2.0 { 0.0 } else { self.velocity * 0.9 };
        }
        // La glissière est verticale.
        self.at.1 += self.velocity * STEP;
    }

    /// Étage où l'on peut aller, et s'il faut descendre (ElevatorInteract).
    pub fn way(&self, stops: &[Stop]) -> Option<(usize, bool)> {
        let here = self.here.filter(|_| self.motion == Motion::Lift && !self.sealed)?;
        let y = stops[here].at.1;
        let links = || stops[here].links.iter().filter_map(|l| linked(stops, *l));
        let below = Some(here).filter(|_| y > self.at.1 + FLOOR).or_else(|| links().find(|&l| stops[l].at.1 > self.at.1 + FLOOR && stops[l].at.1 > y));
        let above = || Some(here).filter(|_| y < self.at.1 - FLOOR).or_else(|| links().find(|&l| stops[l].at.1 < self.at.1 - FLOOR && stops[l].at.1 < y));
        below.map(|l| (l, true)).or_else(|| above().map(|l| (l, false)))
    }

    /// Monte-charge : assez vite pour qu'on l'entende.
    pub fn rumbles(&self) -> bool {
        self.velocity.abs() > 1.0
    }

    /// Un anneau prend l'angle de la roue qu'il représente, au lieu de tourner seul.
    pub fn mimic(&mut self, angle: f32) {
        (self.on, self.angle) = (false, angle);
    }

    pub fn call(&mut self, stop: usize) {
        self.goal = Some(stop);
    }

    /// Vrai s'il a bougé depuis la dernière fois.
    pub fn stirred(&mut self) -> bool {
        std::mem::replace(&mut self.shown, (self.at, self.angle)) != (self.at, self.angle)
    }

    /// Il n'est plus comme l'éditeur l'a laissé : à retenir en quittant le niveau.
    pub fn altered(&self) -> bool {
        (self.at, self.angle, self.on) != self.start
    }

    /// Le met à cette distance de sa place de départ.
    pub fn shift(&mut self, by: Vec2) {
        self.at = (self.start.0 .0 + by.0, self.start.0 .1 + by.1);
    }

    /// Angle parcouru depuis le départ.
    pub fn turned(&self) -> f32 {
        self.angle - self.start.1
    }

    /// Où se trouve maintenant ce qui était en `p` au départ.
    pub fn carry(&self, p: Vec2) -> Vec2 {
        let (s, c) = self.turned().sin_cos();
        let (x, y) = (p.0 - self.start.0 .0, p.1 - self.start.0 .1);
        (self.at.0 + x * c - y * s, self.at.1 + x * s + y * c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stops() -> Vec<Stop> {
        let stop = |id, y, to: i32| Stop { id, at: (0.0, y), links: vec![to], tag: Some("2".into()) };
        vec![stop(1, 0.0, 2), stop(2, -100.0, 1)]
    }

    #[test]
    fn plateforme_aller_et_retour() {
        let mut rig = Rig::new(9, None, Motion::Glide, true, (0.0, -10.0), 0.0, 0.5);
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for _ in 0..1000 {
            rig.step(&stops(), None);
            (low, high) = (low.min(rig.at.1), high.max(rig.at.1));
        }
        assert!((-100.0..-97.0).contains(&low) && (-3.0..0.0).contains(&high), "{low} {high}");
    }

    #[test]
    fn monte_charge_a_l_appel() {
        let stops = stops();
        let mut rig = Rig::new(9, Some("2".into()), Motion::Lift, true, (0.0, 0.8), 0.0, 0.0);
        let near = Some((3.0, -50.0));
        rig.step(&stops, near);
        assert_eq!(rig.at.1, 0.8);
        let (stop, down) = rig.way(&stops).unwrap();
        assert_eq!((stop, down), (1, false));
        rig.call(stop);
        for _ in 0..600 {
            rig.step(&stops, near);
        }
        assert!((rig.at.1 + 100.0).abs() < 2.0, "{}", rig.at.1);
        assert_eq!(rig.way(&stops), Some((0, true)));
        // Le joueur est reparti : il le retrouve à son étage.
        rig.step(&stops, Some((200.0, 0.0)));
        assert!(rig.at.1.abs() < 1.0);
        rig.sealed = true;
        assert_eq!(rig.way(&stops), None);
    }

    #[test]
    fn roue_et_sa_charge() {
        let mut rig = Rig::new(9, None, Motion::Spin, true, (10.0, 0.0), 0.0, std::f32::consts::FRAC_PI_2);
        rig.step(&[], None);
        let (x, y) = rig.carry((15.0, 0.0));
        assert!((x - 10.0).abs() < 1e-4 && (y - 5.0).abs() < 1e-4);
        rig.on = false;
        rig.step(&[], None);
        assert_eq!(rig.turned(), std::f32::consts::FRAC_PI_2);
    }
}
