//! Squelettes qui se brisent, puis se recomposent quand le joueur s'approche (Reform, HumanDeadUpdate).
use crate::anim::Pose;
use crate::level::UNIT;
use crate::loot::Dice;
use crate::physics::{support, Solid, Vec2, GRAVITY, STEP};

/// Les os se rassemblent pendant les dernières secondes.
const GATHER: f32 = 2.5;

/// Chaque pièce vole et tombe de son côté : vitesse et rotation, nulles une fois au sol.
pub type Wreck = Vec<(Vec2, f32)>;

pub fn wreck(pieces: usize, dice: &mut Dice) -> Wreck {
    (0..pieces).map(|_| (((dice.roll() * 2.0 - 1.0) * 14.0, -dice.roll() * 16.0), (dice.roll() * 2.0 - 1.0) * 8.0)).collect()
}

/// Un pas de chute. `hidden` : une pièce que l'on ne voit pas ne bouge pas.
pub fn scatter(poses: &mut [Pose], wreck: &mut Wreck, at: Vec2, facing_left: bool, solids: &[Solid], hidden: impl Fn(&Pose) -> bool) {
    let way = if facing_left { -1.0 } else { 1.0 };
    for (pose, (velocity, spin)) in poses.iter_mut().zip(wreck) {
        if *velocity == (0.0, 0.0) || hidden(pose) {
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

/// Un squelette en morceaux.
pub struct Bones {
    /// ReformTime et ReformDistance (0 : d'où que vienne le joueur).
    delay: f32,
    reach: f32,
    /// Depuis quand il se prépare ; None : le joueur n'est pas encore venu.
    clock: Option<f32>,
    /// Sa pose debout, et sa pose du moment.
    whole: Vec<Pose>,
    poses: Vec<Pose>,
    wreck: Wreck,
    dice: Dice,
    /// Il gisait là dès l'arrivée du joueur : il se relève plus vite la première fois.
    old: bool,
    /// KillSkeleton : il ne se relèvera plus.
    pub spent: bool,
}

impl Bones {
    pub fn new((delay, reach): (f32, f32), old: bool, seed: i32) -> Bones {
        Bones { delay, reach, clock: None, whole: vec![], poses: vec![], wreck: vec![], dice: Dice::new(seed.unsigned_abs().into()), old, spent: false }
    }

    /// Un pas, mort. `poses` : sa pose, remplacée par celle de ses os. Vrai quand il se relève.
    pub fn lie(&mut self, poses: &mut Vec<Pose>, at: Vec2, facing_left: bool, hero: Option<Vec2>, solids: &[Solid]) -> bool {
        if self.whole.is_empty() {
            (self.whole, self.poses) = (poses.clone(), poses.clone());
            self.wreck = wreck(poses.len(), &mut self.dice);
            if self.old {
                for _ in 0..180 {
                    scatter(&mut self.poses, &mut self.wreck, at, facing_left, solids, |_| false);
                }
            }
        }
        if self.clock.is_none() && !self.spent && hero.is_some_and(|h| self.reach == 0.0 || (h.0 - at.0).hypot(h.1 - at.1) < self.reach) {
            self.clock = Some(if self.old { GATHER } else { 0.0 });
        }
        if let Some(clock) = self.clock.as_mut().filter(|_| !self.spent) {
            *clock += STEP;
            if *clock > self.delay {
                (self.clock, self.whole, self.old) = (None, vec![], false);
                return true;
            }
        }
        if self.clock.is_some_and(|c| c > self.delay - GATHER) && !self.spent {
            for (p, w) in self.poses.iter_mut().zip(&self.whole) {
                let near = |a: f32, b: f32| a + (b - a) * 0.05;
                *p = Pose { x: near(p.x, w.x), y: near(p.y, w.y), rotation: near(p.rotation, w.rotation) };
            }
        } else {
            scatter(&mut self.poses, &mut self.wreck, at, facing_left, solids, |_| false);
        }
        poses.clone_from(&self.poses);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::{Kind, Polygon};

    #[test]
    fn il_tombe_en_morceaux_et_se_releve() {
        let floor = [Solid { shape: Polygon::rectangle((0.0, 4.5), (100.0, 1.0), 0.0).unwrap(), kind: Kind::Plain, climbable: false, motion: (0.0, 0.0), lift: false, surface: Default::default() }];
        let standing = vec![Pose { x: 0.0, y: -60.0, rotation: 0.0 }, Pose { x: 5.0, y: 40.0, rotation: 1.0 }];
        let mut bones = Bones::new((7.5, 15.0), false, 4);
        let mut poses = standing.clone();
        // Personne : il reste à terre.
        for _ in 0..1200 {
            assert!(!bones.lie(&mut poses, (0.0, 0.0), false, Some((40.0, 0.0)), &floor));
        }
        assert!(poses.iter().all(|p| p.y > 60.0), "{}", poses[0].y);
        let steps = (0..1000).find(|_| bones.lie(&mut poses, (0.0, 0.0), false, Some((3.0, 0.0)), &floor)).unwrap();
        assert!((449..453).contains(&steps), "{steps}");
        assert!((poses[0].y + 60.0).abs() < 2.0);
        bones.spent = true;
        assert!((0..1000).all(|_| !bones.lie(&mut poses, (0.0, 0.0), false, Some((3.0, 0.0)), &floor)));
    }
}
