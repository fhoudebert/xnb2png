//! Flèches, armes lancées et bombes (CreateProjectile de CWeaponsFunc.cs, CharacterObjectDamage
//! et CauseExplosion d'OFunc.cs). Un projectile est un segment qui vole la pointe en avant.
use crate::actors::{self, Fixed};
use crate::combat::{Blow, Outcome};
use crate::crowd::Crowd;
use crate::equipment::Gear;
use crate::game::Play;
use crate::inventory::{Lesson, Ware};
use crate::memory::Left;
use crate::level::{Level, UNIT};
use crate::objects::Class;
use crate::physics::{Polygon, Solid, Vec2, GRAVITY, STEP};

/// Durée pendant laquelle un trait brisé reste visible.
const BROKEN_TIME: f32 = 3.0;
/// RemoveInHand des bombes, à défaut d'autre mèche.
const FUSE: f32 = 2.0;

/// Champs de GameObjectClass utiles au vol.
#[derive(Clone, Debug)]
pub struct Ammo {
    pub classfile: String,
    /// Vitesse de départ, en unités par seconde.
    pub speed: f32,
    damage: f32,
    slow: f32,
    fast: f32,
    /// Au-delà de cette vitesse, il se plante.
    stick: f32,
    bounce: f32,
    spins: bool,
    damping: f32,
    length: f32,
    /// Ce que le choc ajoute à TotalForce, par unité de vitesse.
    punch: f32,
    pub shield_damage: f32,
    /// Solidité perdue au choc : 1. Zéro : il ne resservira pas.
    vanishes: bool,
    pub number: usize,
    explosion: Option<Explosion>,
    on_impact: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Explosion {
    pub size: f32,
    pub damage: f32,
    fuse: f32,
}

impl Ammo {
    pub fn read(class: &Class, classfile: &str) -> Self {
        let n = |name, default: f32| class.number(name).unwrap_or(default);
        let (w, h) = (n("Width", 1.0), n("Height", 1.0));
        let mass = (w * h * n("Density", 0.45)).max(0.01);
        // ApplyForce agit pendant un pas.
        let speed = class.number("ProjLaunchVelocity").filter(|v| *v > 0.0).unwrap_or(n("ProjLaunchForce", 0.0) * STEP / mass);
        let size = n("ExplodeSize", 0.0);
        let on_impact = class.flag("ExplodeOnCollision");
        let explodes = size > 0.0 && (on_impact || class.flag("ExplodeOnRemove"));
        Ammo {
            classfile: classfile.to_string(),
            speed,
            damage: n("MaxDamage", 0.0),
            slow: n("ProjMinDamageVelocity", 0.0),
            fast: n("ProjMaxDamageVelocity", 0.0),
            stick: n("ProjStickVelocity", 0.0),
            bounce: n("Restitution", 0.3),
            spins: class.flag("ProjAllowSpin"),
            damping: n("LinearDamping", 1.0),
            length: h,
            punch: mass * 200.0 * n("PushMultiply", 1.0),
            shield_damage: n("ShieldDamageMultiply", 1.0),
            vanishes: class.number("RemoveAfterHitTime").is_some_and(|t| t > 0.0 && t < 1.0),
            number: n("ProjectileNumber", 1.0) as usize,
            explosion: explodes.then(|| Explosion { size, damage: n("ExplodeDamage", 0.0), fuse: n("RemoveInHand", FUSE) }),
            on_impact,
        }
    }

    pub fn train(&mut self, lesson: &Lesson) {
        self.damage *= 1.0 + lesson.damage;
    }

    /// CharacterObjectDamage : rien sous la vitesse minimale, le double à pleine vitesse.
    fn harm(&self, speed: f32) -> f32 {
        if speed < self.slow {
            0.0
        } else if self.slow > 0.0 {
            self.damage * (1.0 + (speed.min(self.fast) - self.slow) / (self.fast - self.slow).max(1.0))
        } else {
            self.damage
        }
    }

    /// Le choc d'un trait allant de `from` à `to`, à la fraction `t` du trajet.
    pub fn blow(&self, damage: f32, from: Vec2, to: Vec2, t: f32, head: bool) -> Blow {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = dx.hypot(dy).max(1e-3);
        let point = (from.0 + dx * t, from.1 + dy * t);
        Blow { damage, point, head, way: (dx / length, dy / length), behind: 1.0, shield_damage: self.shield_damage, interrupts: true }
    }

    /// Points du trajet à venir, tous les deux pas, pour montrer la visée.
    pub fn path(&self, from: Vec2, velocity: Vec2, solids: &[Solid]) -> Vec<Vec2> {
        let (mut at, mut v) = (from, velocity);
        let mut points = Vec::new();
        for i in 0..60 {
            v.1 += GRAVITY * STEP;
            let slow = 1.0 - self.damping * STEP;
            v = (v.0 * slow, v.1 * slow);
            let next = (at.0 + v.0 * STEP, at.1 + v.1 * STEP);
            if obstacle(solids, at, next).is_some() {
                break;
            }
            at = next;
            if i % 2 == 1 {
                points.push(at);
            }
        }
        points
    }

    /// Angle de tir (positif vers le haut) qui atteint `to`, portée et chute comprises.
    pub fn aim(&self, from: Vec2, to: Vec2) -> f32 {
        let (dx, dy) = ((to.0 - from.0).abs().max(0.1), from.1 - to.1);
        let time = dx.hypot(dy) / self.speed.max(1.0);
        (dy + 0.5 * GRAVITY * time * time).atan2(dx)
    }
}

/// Qui a tiré : le joueur ne se blesse pas, ses adversaires non plus entre eux.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Owner {
    Player,
    Foe(usize),
}

/// Demande de tir, émise par un personnage au moment où il lâche le coup.
pub struct Launch {
    pub owner: Owner,
    pub ammo: Ammo,
    pub image: Gear,
    pub color: [f32; 4],
    pub from: Vec2,
    /// Point du corps d'où vérifier qu'aucun mur ne sépare l'arme du tireur.
    pub center: Vec2,
    pub velocity: Vec2,
    /// Objet et solidité, pour pouvoir le ramasser ensuite.
    pub ware: Option<(Ware, f32)>,
}

enum State {
    Flying,
    /// Planté dans le décor, ou posé au sol.
    Resting,
    /// Planté dans un personnage : son rang, et l'écart à son centre.
    Carried(usize, Vec2),
}

struct Shot {
    launch: Launch,
    position: Vec2,
    velocity: Vec2,
    rotation: f32,
    state: State,
    age: f32,
    /// Âge auquel il disparaît (ou explose).
    until: f32,
}

#[derive(Default)]
pub struct Shots {
    list: Vec<Shot>,
}

/// Premier solide rencontré de `a` à `b` : point (0 à 1) et normale.
fn obstacle(solids: &[Solid], a: Vec2, b: Vec2) -> Option<(usize, f32, Vec2)> {
    let hits = solids.iter().enumerate().filter(|(_, s)| s.opaque());
    hits.filter_map(|(i, s)| s.shape.entry(a, b).filter(|(_, n)| *n != (0.0, 0.0)).map(|(t, n)| (i, t, n))).min_by(|x, y| x.1.total_cmp(&y.1))
}

impl Shots {
    fn add(&mut self, mut launch: Launch, solids: &[Solid]) {
        // L'arme dépasse d'un mur : le trait part du corps.
        if obstacle(solids, launch.center, launch.from).is_some() {
            launch.from = launch.center;
        }
        let until = launch.ammo.explosion.filter(|_| !launch.ammo.on_impact).map_or(f32::MAX, |e| e.fuse);
        let (x, y) = launch.velocity;
        self.list.push(Shot { position: launch.from, velocity: (x, y), rotation: y.atan2(x) + std::f32::consts::FRAC_PI_2, state: State::Flying, age: 0.0, until, launch });
    }

    /// Un pas de 1/60 s : départs, vol, impacts et explosions.
    pub fn update<'a>(&mut self, level: &mut Level, mut play: Option<&mut Play<'a>>, mut crowd: Option<&mut Crowd<'a>>) {
        for launch in play.as_deref_mut().map(Play::launches).into_iter().flatten() {
            self.add(launch, &level.solids);
        }
        for launch in crowd.as_deref_mut().map(Crowd::launches).into_iter().flatten() {
            self.add(launch, &level.solids);
        }
        let mut blasts = Vec::new();
        for shot in &mut self.list {
            shot.age += STEP;
            match shot.state {
                State::Flying => {
                    if let Some(blast) = shot.fly(level, play.as_deref_mut(), crowd.as_deref_mut()) {
                        blasts.push((blast, shot.position, shot.launch.owner));
                    }
                }
                State::Carried(who, offset) => match crowd.as_ref().and_then(|c| c.center(who)) {
                    Some(center) => shot.position = (center.0 + offset.0, center.1 + offset.1),
                    // Le corps a disparu : le trait aussi.
                    None => shot.until = 0.0,
                },
                State::Resting => {}
            }
            if shot.age >= shot.until {
                blasts.extend(shot.launch.ammo.explosion.map(|e| (e, shot.position, shot.launch.owner)));
            }
        }
        self.list.retain(|s| s.age < s.until);
        for (blast, at, owner) in blasts {
            level.explode(at, blast.size);
            if let Some(crowd) = crowd.as_deref_mut() {
                crowd.blast(blast, at, owner, &level.solids);
            }
            if let Some(play) = play.as_deref_mut() {
                play.blast(blast, at, &level.solids);
            }
        }
    }

    pub fn draw(&self) -> Vec<Fixed> {
        self.list.iter().map(|s| {
            let fade = if s.launch.ammo.explosion.is_some() { 1.0 } else { ((s.until - s.age) / 0.5).clamp(0.0, 1.0) };
            let [r, g, b, a] = s.launch.color;
            actors::sprite(s.launch.image, (s.position.0 * UNIT, s.position.1 * UNIT), s.rotation, [r, g, b, a * fade])
        }).collect()
    }

    /// Ce que le joueur, en `position`, peut reprendre : nom et point au-dessus de l'objet (pixels).
    pub fn within(&self, position: Vec2, size: Vec2, accepts: impl Fn(&Ware) -> bool) -> Option<(String, (f32, f32))> {
        self.reach(position, size, accepts).map(|i| {
            let s = &self.list[i];
            let name = s.launch.ware.as_ref().map_or(String::new(), |w| w.0.name.clone());
            (name, (s.position.0 * UNIT, (s.position.1 - s.launch.ammo.length / 2.0) * UNIT))
        })
    }

    pub fn take(&mut self, position: Vec2, size: Vec2, accepts: impl Fn(&Ware) -> bool) -> Option<(Ware, f32)> {
        let i = self.reach(position, size, accepts)?;
        self.list.remove(i).launch.ware
    }

    /// Traits encore entiers ; ceux qui volent tomberont là.
    pub fn left(&self) -> impl Iterator<Item = Left> + '_ {
        let whole = self.list.iter().filter(|s| s.until == f32::MAX && s.launch.ammo.explosion.is_none() && !matches!(s.state, State::Carried(..)));
        whole.filter_map(|s| s.launch.ware.as_ref().map(|(w, strength)| Left { classfile: w.classfile.clone(), position: s.position, strength: Some(*strength), rotation: s.rotation, resting: matches!(s.state, State::Resting) }))
    }

    fn reach(&self, position: Vec2, size: Vec2, accepts: impl Fn(&Ware) -> bool) -> Option<usize> {
        self.list.iter().position(|s| {
            let near = (s.position.0 - position.0).abs() < size.0 / 2.0 + 1.5 && (s.position.1 - position.1).abs() < size.1 / 2.0 + 1.5;
            near && s.until == f32::MAX && matches!(s.state, State::Resting) && s.launch.ware.as_ref().is_some_and(|(w, _)| accepts(w))
        })
    }
}

impl Shot {
    /// Avance d'un pas ; renvoie l'explosion si l'impact la déclenche.
    fn fly(&mut self, level: &mut Level, play: Option<&mut Play>, crowd: Option<&mut Crowd>) -> Option<Explosion> {
        let ammo = self.launch.ammo.clone();
        self.velocity.1 += GRAVITY * STEP;
        let slow = 1.0 - ammo.damping * STEP;
        self.velocity = (self.velocity.0 * slow, self.velocity.1 * slow);
        let speed = self.velocity.0.hypot(self.velocity.1);
        if speed < 1e-3 {
            return None;
        }
        let way = (self.velocity.0 / speed, self.velocity.1 / speed);
        // La pointe mène ; ce qui tourne est traité par son centre.
        let lead = if ammo.spins || ammo.explosion.is_some() { 0.3 } else { ammo.length / 2.0 };
        let (from, move_by) = (self.position, (self.velocity.0 * STEP, self.velocity.1 * STEP));
        let to = (from.0 + move_by.0 + way.0 * lead, from.1 + move_by.1 + way.1 * lead);
        let wall = obstacle(&level.solids, from, to);
        let limit = wall.map_or(1.0, |w| w.1);
        // Un personnage avant le mur ?
        if ammo.explosion.is_none() || ammo.on_impact {
            let harm = ammo.harm(speed);
            let struck = match self.launch.owner {
                Owner::Player => crowd.and_then(|c| c.shot(from, to, limit, harm, &ammo)),
                Owner::Foe(_) => play.and_then(|p| p.shot(from, to, limit, harm, &ammo)).map(|(t, o)| (usize::MAX, t, o, (0.0, 0.0))),
            };
            if let Some((who, t, outcome, center)) = struck {
                self.position = (from.0 + (to.0 - from.0) * t - way.0 * lead * 0.6, from.1 + (to.1 - from.1) * t - way.1 * lead * 0.6);
                if ammo.on_impact {
                    self.until = 0.0;
                    return None;
                }
                self.wear();
                if stays(who, outcome, speed > ammo.stick && ammo.stick > 0.0) {
                    // Planté : il suit le corps et disparaît avec lui.
                    self.state = State::Carried(who, (self.position.0 - center.0, self.position.1 - center.1));
                } else {
                    // Dévié par le bouclier, ou amorti : il retombe.
                    self.velocity = (-self.velocity.0 * 0.15, -self.velocity.1.abs() * 0.1 - 5.0);
                }
                return None;
            }
        }
        // Une caisse cède sous le trait, qui perd de son élan.
        if level.pierce(from, (from.0 + (to.0 - from.0) * limit, from.1 + (to.1 - from.1) * limit), speed * ammo.punch) {
            self.velocity = (self.velocity.0 * 0.5, self.velocity.1 * 0.5);
        }
        match wall {
            None => {
                self.position = (from.0 + move_by.0, from.1 + move_by.1);
                if ammo.spins {
                    self.rotation += 12.0 * STEP * self.velocity.0.signum();
                } else if ammo.explosion.is_none() {
                    self.rotation = way.1.atan2(way.0) + std::f32::consts::FRAC_PI_2;
                }
            }
            Some((_, t, normal)) => {
                let point = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
                if ammo.on_impact {
                    self.until = 0.0;
                    return None;
                }
                if let Some(zone) = Polygon::rectangle(point, (0.6, 0.6), 0.0) {
                    level.batter(&[zone], speed * ammo.punch);
                }
                self.position = (point.0 - way.0 * lead * 0.7, point.1 - way.1 * lead * 0.7);
                if ammo.explosion.is_some() {
                    self.rebound(normal, ammo.bounce);
                } else if ammo.stick > 0.0 && speed > ammo.stick {
                    self.wear();
                    // La pointe entre dans le mur, même si l'arme tournait.
                    self.rotation = way.1.atan2(way.0) + std::f32::consts::FRAC_PI_2;
                    self.state = State::Resting;
                } else if speed < 12.0 && normal.1 < -0.5 {
                    self.state = State::Resting;
                    // Couché le long du sol.
                    self.rotation = normal.1.atan2(normal.0) + std::f32::consts::PI;
                } else {
                    self.rebound(normal, ammo.bounce);
                    if ammo.vanishes {
                        self.until = self.age + 0.05;
                    }
                }
            }
        }
        // Tombé hors du niveau.
        if self.age > 20.0 {
            self.until = self.age;
        }
        None
    }

    fn rebound(&mut self, normal: Vec2, bounce: f32) {
        let into = self.velocity.0 * normal.0 + self.velocity.1 * normal.1;
        let along = (self.velocity.0 - into * normal.0, self.velocity.1 - into * normal.1);
        self.velocity = (along.0 * 0.7 - into * normal.0 * bounce, along.1 * 0.7 - into * normal.1 * bounce);
        self.position = (self.position.0 + normal.0 * 0.05, self.position.1 + normal.1 * 0.05);
    }

    /// Un choc coûte un point de solidité ; à zéro, le trait est brisé.
    fn wear(&mut self) {
        let left = self.launch.ware.as_mut().map(|(ware, strength)| {
            *strength -= 1.0;
            ware.strength <= 0.0 || *strength > 0.0
        });
        if left != Some(true) {
            self.until = self.until.min(self.age + BROKEN_TIME);
        }
    }
}

/// Le trait reste-t-il planté dans sa cible ?
fn stays(who: usize, outcome: Outcome, fast: bool) -> bool {
    who != usize::MAX && fast && matches!(outcome, Outcome::Hurt | Outcome::Killed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat;
    use crate::physics::Kind;

    fn arrow() -> Ammo {
        Ammo {
            classfile: String::new(), speed: 200.0, damage: 12.0, slow: 50.0, fast: 200.0, stick: 30.0, bounce: 0.3, spins: false, damping: 1.0,
            length: 2.5, punch: 1.0, shield_damage: 1.0, vanishes: false, number: 1, explosion: None, on_impact: false,
        }
    }

    #[test]
    fn degats_selon_la_vitesse() {
        let a = arrow();
        assert_eq!((a.harm(40.0), a.harm(50.0), a.harm(200.0), a.harm(300.0)), (0.0, 12.0, 24.0, 24.0));
    }

    #[test]
    fn visee_qui_compense_la_chute() {
        let a = arrow();
        let angle = a.aim((0.0, 0.0), (40.0, 0.0));
        let path = a.path((0.0, 0.0), (200.0 * angle.cos(), -200.0 * angle.sin()), &[]);
        let near = path.iter().min_by(|p, q| (p.0 - 40.0).abs().total_cmp(&(q.0 - 40.0).abs())).unwrap();
        assert!(near.1.abs() < 1.0, "{near:?}");
    }

    #[test]
    fn mur_qui_abrite_du_souffle() {
        let blast = Explosion { size: 13.0, damage: 35.0, fuse: 2.0 };
        let wall = Solid { shape: Polygon::rectangle((3.0, 0.0), (1.0, 10.0), 0.0).unwrap(), kind: Kind::Plain, climbable: false };
        let hurt = |solids: &[Solid]| combat::blown(blast, (0.0, 0.0), (6.5, 0.0), solids).map(|(b, _)| b.damage);
        assert!((hurt(&[]).unwrap() - 35.0).abs() < 0.01);
        assert!(hurt(&[wall]).is_none());
        assert!(combat::blown(blast, (0.0, 0.0), (14.0, 0.0), &[]).is_none());
    }
}
