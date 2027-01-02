//! Animaux : chiens et loups (Dog.cs), oiseaux (Bird.cs), petites bêtes (Vermin.cs), cerfs et
//! chevaux (Ungulate.cs), poissons et hippocampes (Fish.cs, Hippocamp.cs). Ils entendent plus qu'ils ne voient : courir, sauter ou frapper les alerte.
use crate::actors::Kind;
use crate::anim::Pose;
use crate::character::Wild;
use crate::combat::{Moves, Stance};
use crate::loot::Dice;
use crate::physics::{Body, Solid, Touch, Vec2, GRAVITY, STEP};
use crate::player::Player;
use crate::scene::Frame;
use crate::waypoints::{clear, distance, Graph, Walker};

/// Hors de l'écran, un animal effrayé se calme.
const AWAY: Vec2 = (42.0, 28.0);
/// Au-delà, le jeu le suspend.
const ASLEEP: Vec2 = (90.0, 60.0);
/// AISearchTime : il cherche ce temps-là celui qu'il a perdu de vue.
const SEARCH: f32 = 13.0;
/// AIJumpAttackRange.
const POUNCE: f32 = 10.0;
/// Force d'un saut : Mass * 5000 pendant un pas.
const SPRING: f32 = 5000.0 * STEP;
/// Body.LinearDamping en vol.
const AIR: f32 = 4.0;
/// Sans os articulés, un cerf s'affaisse en ce temps-là.
const COLLAPSE: f32 = 0.45;
/// Part de la force d'une monture que le frottement lui laisse.
const PULL: f32 = 0.35;

/// Animations de chaque espèce ; celles d'un autre animal manquent, sans gêner.
pub fn animations(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Dog => &["idle", "walk", "run", "turn", "turn-back", "idle-sit", "sit-up", "jump-up", "jump-down", "die01"],
        Kind::Bird => &["idle", "fly", "walk", "inair"],
        Kind::Vermin => &["rabbit-idle01", "rabbit-walk", "rabbit-run", "rabbit-jump", "rat-walk", "rat-run", "rat-jumptest", "squirrel-idle01", "squirrel-run", "squirrel-jump"],
        Kind::Ungulate => &["base", "deer-walk", "deer-run", "horse-walk", "horse-run", "horse-walk-backwards", "jump-up", "jump-down", "turn", "turn-back", "idle-grazing", "idle-looking"],
        Kind::Fish => &["idle-bobbing", "swim", "feeding", "idle-flopping"],
        Kind::Hippocamp => &["idle", "swim"],
        _ => &[],
    }
}

/// Ce que l'animal perçoit du joueur pendant ce pas.
#[derive(Clone, Copy)]
pub struct Sense {
    pub hero: Vec2,
    pub alive: bool,
    /// Distance à laquelle on entend le joueur ; nulle s'il marche ou s'accroupit.
    pub noise: f32,
    /// Son arme mérite qu'on recule (AIThreatLevel).
    pub threat: bool,
    pub hostile: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mood {
    Still,
    /// Il va et vient ; un oiseau vole sans se poser.
    Wander,
    Scared,
    Hunt,
    /// Il court où il a perdu sa proie, jusqu'à cet instant.
    Seek(f32),
    /// Il regagne sa place.
    Return,
}

/// Où il veut aller pendant ce pas.
#[derive(Clone, Copy, Default)]
struct Steer {
    way: f32,
    lift: f32,
    walking: bool,
    jump: Option<f32>,
    /// Il se laisse tomber à travers la plateforme.
    drop: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Turn {
    No,
    Going(f32),
    Coming(f32),
}

pub struct Beast {
    kind: Kind,
    wild: Wild,
    /// AIState du niveau, qu'il retrouve une fois calmé.
    habit: Mood,
    mood: Mood,
    flying: bool,
    /// InWaterPercent, pour ceux qui nagent ; None au sec.
    pub deep: Option<f32>,
    home: Vec2,
    dice: Dice,
    time: f32,
    /// Vitesse de course et de vol, retirées toutes les dix secondes.
    pace: f32,
    next_pace: f32,
    path: Vec<usize>,
    last: Option<usize>,
    next_search: f32,
    /// Promenade : point d'où il part, but, et quand il repartira.
    stroll: Option<(usize, Vec2, f32)>,
    /// Dernier endroit où il a vu le joueur.
    seen: Vec2,
    /// Depuis quand il n'avance plus vers le prochain point.
    stuck: f32,
    last_bite: f32,
    retreat_until: f32,
    next_roll: f32,
    next_jump: f32,
    turn: Turn,
    still_since: f32,
    rising: f32,
    /// Geste au repos : brouter, regarder autour.
    gesture: Option<(usize, f32)>,
    next_gesture: f32,
    tilt: f32,
    fallen: f32,
    /// Où il sait que se trouve le joueur, s'il doit réagir à une blessure.
    hero: Vec2,
    /// Entravé, il ne peut que marcher.
    pub hobbled: bool,
    /// Il mord pendant ce pas.
    pub bites: bool,
    pub jaws: Jaws,
    /// IgnoreLOS : aucun mur ne lui cache sa proie.
    pub keen: bool,
    /// Tangente du sol sous lui.
    floor: Option<Vec2>,
    /// Part de sa force qu'il emploie.
    effort: f32,
    /// GoToOverride : il y court, quoi qu'il voie ; et l'allure qu'un scénario lui impose.
    pub goal: Option<Vec2>,
    pub gait: Option<f32>,
    pub led: bool,
    /// Il contourne un obstacle jusqu'à ce moment.
    detour: f32,
}

/// Ce que demande le cavalier pendant un pas.
#[derive(Clone, Copy, Default, Debug)]
pub struct Order {
    /// De -1 à 1 : vers la gauche ou la droite, vers le haut ou le bas.
    pub way: f32,
    pub lift: f32,
    pub walk: bool,
    pub jump: bool,
    pub jump_held: bool,
    /// Descendre à travers la plateforme.
    pub drop: bool,
    /// Il regarde à gauche, et sa monture avec lui.
    pub left: bool,
}

/// D'où il mord (AIRangeMin, AIRangeMax), et le temps qu'il passe ensuite à dépasser sa proie (AI_RunPassTime).
#[derive(Clone, Copy)]
pub struct Jaws {
    pub near: f32,
    pub reach: f32,
    pub run_past: f32,
}

/// dog_bite.
const BITE: Jaws = Jaws { near: 3.0, reach: 6.0, run_past: 2.0 };

impl Beast {
    pub fn new(kind: Kind, wild: Wild, state: &str, home: Vec2, seed: i32) -> Beast {
        let habit = if state.starts_with("WANDER") { Mood::Wander } else { Mood::Still };
        let mut dice = Dice::new(seed.unsigned_abs().into());
        let first = dice.roll() * 6.0;
        Beast {
            kind, wild, habit, mood: habit, flying: kind == Kind::Bird && habit == Mood::Wander, deep: None, home, dice, time: 0.0,
            pace: 0.0, next_pace: 0.0, path: vec![], last: None, next_search: 0.0, stroll: None, seen: home, stuck: 0.0, last_bite: f32::MIN,
            retreat_until: 0.0, next_roll: 0.0, next_jump: 0.0, turn: Turn::No, still_since: 0.0, rising: 0.0, gesture: None,
            next_gesture: first, tilt: 0.0, fallen: 0.0, hero: home, hobbled: false, bites: false, jaws: BITE, keen: false, floor: None, effort: 1.0, goal: None, gait: None, led: false, detour: 0.0,
        }
    }

    /// NoBones : il disparaît en un nuage, de plumes pour un oiseau.
    pub fn bursts(&self) -> Option<&'static str> {
        match self.kind {
            Kind::Bird => Some("bleed-explosion-feathers"),
            Kind::Vermin | Kind::Fish => Some("bleed-explosion-chunks"),
            _ => None,
        }
    }

    /// Son AIState.
    pub fn temper(&self) -> &'static str {
        match self.mood {
            Mood::Still => "STATIONARY",
            Mood::Wander => "WANDER",
            Mood::Scared => "SCARED",
            Mood::Hunt => "COMBAT",
            Mood::Seek(_) => "FINDENEMY",
            Mood::Return => "RETURN",
        }
    }

    pub fn hunting(&self) -> bool {
        matches!(self.mood, Mood::Hunt | Mood::Seek(_))
    }

    /// Trop loin du joueur pour qu'on s'en occupe. Une bête en chasse, emportée par sa course, revient.
    pub fn asleep(&self, at: Vec2, sense: Option<&Sense>) -> bool {
        self.goal.is_none() && !self.hunting() && sense.is_some_and(|s| (s.hero.0 - at.0).abs() > ASLEEP.0 || (s.hero.1 - at.1).abs() > ASLEEP.1)
    }

    fn become_(&mut self, mood: Mood) {
        if std::mem::discriminant(&self.mood) != std::mem::discriminant(&mood) {
            (self.path, self.last, self.next_search, self.stroll) = (vec![], None, 0.0, None);
            self.still_since = self.time;
            if self.kind == Kind::Dog && self.sitting() && mood != Mood::Still {
                self.rising = self.time + 0.4;
            }
        }
        self.mood = mood;
        if self.kind == Kind::Bird {
            self.flying = mood != Mood::Still;
        }
    }

    fn sitting(&self) -> bool {
        self.kind == Kind::Dog && self.mood == Mood::Still && self.time - self.still_since > 3.0
    }

    /// AI.Hurt : il fuit ou se retourne contre le joueur, selon sa fiche.
    pub fn startle(&mut self) {
        if self.wild.hunts {
            if !self.hunting() {
                self.seen = self.hero;
                self.become_(Mood::Seek(self.time + SEARCH));
            }
        } else if self.wild.timid {
            self.become_(Mood::Scared);
        }
    }

    fn walker(&self) -> Walker {
        Walker { flies: self.kind == Kind::Bird, jumps: self.wild.auto_jump, climbs: false, swims: self.kind.swims() }
    }

    /// AI.Hear et CheckForCharacters.
    fn notice(&mut self, at: Vec2, sight: Option<f32>, sense: &Sense, solids: &[Solid]) {
        let far = distance(at, sense.hero);
        let offscreen = (sense.hero.0 - at.0).abs() > AWAY.0 || (sense.hero.1 - at.1).abs() > AWAY.1;
        let keen = self.keen;
        let sees = || keen || clear(solids, at, sense.hero);
        let heard = sense.alive && !offscreen && far < sense.noise;
        let sight = sight.or((sense.hostile && self.wild.hunts).then_some(50.0));
        match self.mood {
            Mood::Hunt => {
                if !sense.alive {
                    self.become_(Mood::Return);
                } else if far > sight.unwrap_or(30.0) || !sees() {
                    self.become_(Mood::Seek(self.time + SEARCH));
                } else {
                    self.seen = sense.hero;
                }
            }
            Mood::Scared => {
                if offscreen && self.kind != Kind::Bird {
                    self.become_(Mood::Still);
                }
            }
            _ => {
                let watched = sense.alive && sight.is_some_and(|d| far < d);
                if (watched || heard) && sees() {
                    if self.wild.hunts {
                        self.seen = sense.hero;
                        self.become_(Mood::Hunt);
                    } else if heard && self.wild.timid && !self.wild.calm {
                        self.become_(Mood::Scared);
                    }
                }
            }
        }
    }

    /// Cherche le chemin s'il le faut, puis va au prochain point (AI.UseWaypoints).
    fn follow(&mut self, at: Vec2, grounded: bool, slow: bool, goal: Vec2, graph: &Graph, solids: &[Solid]) -> Steer {
        if self.next_search < self.time {
            self.path = graph.route(at, goal, self.walker(), solids);
            self.last = None;
            let first = self.path.first().map_or(0.0, |i| distance(graph.points[*i].at, at));
            self.next_search = self.time + 4.0 + first / 2.0;
        }
        let Some(&next) = self.path.first() else { return self.toward(at, goal, None) };
        let to = graph.points[next].at;
        let margin = if slow { 5.0 } else { 2.5 };
        // Les points sont à hauteur d'homme, plus haut que le dos d'un animal.
        if (to.0 - at.0).abs() < margin && (to.1 - at.1).abs() < 5.0 && (grounded || self.flying) {
            self.path.remove(0);
            self.last = Some(next);
            if let Some(&after) = self.path.first() {
                self.next_search = self.time + 2.0 + distance(graph.points[after].at, at) / 2.0;
            }
        } else if slow {
            self.next_search -= 0.1;
        }
        self.stuck = if slow && !self.flying { self.stuck + STEP } else { 0.0 };
        if self.stuck > 1.0 {
            // Le chemin est bouché : effrayé, il en choisira un autre.
            (self.path, self.stuck) = (vec![], 0.0);
        }
        let jump = self.last.is_some_and(|l| graph.leaps(l, next)) && grounded;
        // Le saut d'une course est moitié moins haut, sauf vers une corniche.
        let high = to.1 < at.1 - 5.0;
        // La plateforme qui le porte passe bien au-dessus du point suivant : il la traverse.
        let under = self.floor.is_some_and(|(x, y)| x > 0.1 && to.1 - (at.1 + y / x * (to.0 - at.0)) > 6.0);
        Steer { drop: under && clear(solids, at, to), ..self.toward(at, to, jump.then(|| if high { leap(at, to) } else { 0.5 })) }
    }

    fn toward(&self, at: Vec2, to: Vec2, jump: Option<f32>) -> Steer {
        let side = |d: f32, margin: f32| if d.abs() < margin { 0.0 } else { d.signum() };
        Steer { way: side(to.0 - at.0, 1.0), lift: side(to.1 - at.1, 2.0), walking: false, jump, drop: false }
    }

    /// AIWanderState : de son point vers un voisin, puis retour, avec des pauses.
    fn wander(&mut self, at: Vec2, graph: &Graph) -> Steer {
        let Some((from, goal, next)) = self.stroll else {
            let who = self.walker();
            let near = graph.open(who).filter(|i| !graph.ways(*i).is_empty() && !graph.points[*i].no_wandering);
            let from = near.min_by(|a, b| distance(graph.points[*a].at, at).total_cmp(&distance(graph.points[*b].at, at)));
            self.stroll = from.map(|i| (i, if self.flying { graph.points[i].at } else { (graph.points[i].at.0, at.1) }, 0.0));
            return Steer::default();
        };
        let off = (at.0 - goal.0).abs();
        if (off < 2.5 && next < self.time) || next < self.time - 10.0 {
            let ways: Vec<usize> = graph.ways(from).iter().filter(|(to, jump)| !jump && !graph.points[*to].no_wandering).map(|w| w.0).collect();
            if !ways.is_empty() {
                let to = ways[self.dice.below(ways.len())];
                let (a, b, u) = (graph.points[from].at, graph.points[to].at, self.dice.roll());
                let goal = (a.0 + (b.0 - a.0) * u, a.1 + (b.1 - a.1) * u);
                if distance(at, goal) >= if self.flying { 10.0 } else { 5.0 } {
                    let pause = if self.flying { 1.0 + self.dice.roll() * 2.0 } else { 4.0 + self.dice.roll() * 3.0 };
                    // Une bête à terre garde son point de départ ; un oiseau passe de l'un à l'autre.
                    self.stroll = Some((if self.flying { to } else { from }, goal, self.time + pause));
                }
            }
        }
        Steer { walking: true, ..self.toward(at, goal, None) }
    }

    /// AICombatState_Attack : il fonce, mord, dépasse sa proie, et recule parfois devant une arme.
    fn hunt(&mut self, at: Vec2, v: Vec2, grounded: bool, sense: &Sense) -> Steer {
        let (dx, far) = (sense.hero.0 - at.0, distance(at, sense.hero));
        let way = if dx < 0.0 { -1.0 } else { 1.0 };
        if self.last_bite > self.time - self.jaws.run_past {
            return Steer { way: if v.0 > 0.0 { 1.0 } else { -1.0 }, ..Steer::default() };
        }
        let mut pounce = false;
        if self.next_roll < self.time {
            self.next_roll = self.time + 1.0;
            if sense.threat && self.retreat_until < self.time && self.dice.roll() < self.wild.retreat {
                self.retreat_until = self.time + 1.0 + self.dice.roll() * 3.0;
            }
            pounce = far < POUNCE && self.dice.roll() < self.wild.pounce;
        }
        if self.retreat_until > self.time + 0.5 && v.0.abs() < 0.5 && self.stuck > 0.5 {
            // Acculé, il fait face.
            self.retreat_until = 0.0;
        }
        self.stuck = if v.0.abs() < 0.5 { self.stuck + STEP } else { 0.0 };
        if self.retreat_until > self.time && far < 25.0 {
            return Steer { way: -way, ..Steer::default() };
        }
        if far < self.jaws.reach {
            self.bites = true;
            self.last_bite = self.time;
        }
        let above = self.next_jump < self.time && sense.hero.1 < at.1 - 3.0 && far < POUNCE;
        if above {
            self.next_jump = self.time + 1.0 + self.dice.roll() * 3.0;
        }
        let jump = if pounce { Some(0.4) } else { above.then(|| leap(at, sense.hero)) }.filter(|_| grounded);
        let way = if far < self.jaws.near && !self.flying { -way } else if dx.abs() > self.jaws.reach { way } else { 0.0 };
        // Sous l'eau, elle plonge ou remonte vers sa proie.
        let dy = sense.hero.1 - at.1;
        let lift = if self.flying && dy.abs() > 1.5 { dy.signum() } else { 0.0 };
        Steer { way, lift, jump, ..Steer::default() }
    }

    fn decide(&mut self, body: &Body, grounded: bool, sense: Option<&Sense>, graph: &Graph, solids: &[Solid]) -> Steer {
        let (at, v) = (body.position, body.velocity);
        let slow = v.0.abs() < 0.5;
        if let Some(goal) = self.goal {
            if distance(goal, self.seen) > 1.0 {
                (self.seen, self.next_search) = (goal, 0.0);
            }
            return self.follow(at, grounded, slow, goal, graph, solids);
        }
        match (self.mood, sense) {
            (Mood::Still, _) => Steer::default(),
            (Mood::Wander, _) => self.wander(at, graph),
            (Mood::Scared, _) => {
                if self.path.is_empty() {
                    let who = self.walker();
                    let all: Vec<usize> = graph.open(who).collect();
                    let refuges: Vec<usize> = all.iter().copied().filter(|i| self.kind == Kind::Dog && graph.points[*i].refuge).collect();
                    let list = if refuges.is_empty() { all } else { refuges };
                    if list.is_empty() {
                        // Nulle part où fuir : droit devant, loin du joueur.
                        let way = sense.map_or(1.0, |s| if s.hero.0 > at.0 { -1.0 } else { 1.0 });
                        return Steer { way, lift: -1.0, ..Steer::default() };
                    }
                    self.seen = graph.points[list[self.dice.below(list.len())]].at;
                    self.next_search = 0.0;
                }
                self.follow(at, grounded, slow, self.seen, graph, solids)
            }
            (Mood::Hunt, Some(sense)) => {
                // Arrêtée par un mur loin de sa proie, elle prend le chemin des points de passage.
                if self.stuck > 1.0 && distance(at, sense.hero) > self.jaws.near {
                    (self.detour, self.stuck, self.next_search) = (self.time + 4.0, 0.0, 0.0);
                }
                if self.detour > self.time && distance(at, sense.hero) > self.jaws.near {
                    return self.follow(at, grounded, slow, sense.hero, graph, solids);
                }
                self.hunt(at, v, grounded, sense)
            }
            (Mood::Seek(until), _) => {
                if until < self.time || distance(at, self.seen) < 3.0 {
                    self.become_(Mood::Return);
                }
                self.follow(at, grounded, slow, self.seen, graph, solids)
            }
            _ => {
                if (at.0 - self.home.0).abs() < 5.0 && (at.1 - self.home.1).abs() < 8.0 {
                    self.become_(self.habit);
                    return Steer::default();
                }
                let walking = distance(at, self.home) < 100.0;
                Steer { walking, ..self.follow(at, grounded, slow, self.home, graph, solids) }
            }
        }
    }

    /// Un pas de vie. Renvoie ce que le corps a touché : la tangente du sol.
    #[allow(clippy::too_many_arguments)]
    pub fn live(&mut self, body: &mut Body, ground: Option<Vec2>, facing_left: &mut bool, sight: Option<f32>, sense: Option<&Sense>, graph: &Graph, solids: &[Solid], moves: Moves) -> Option<Vec2> {
        self.time += STEP;
        self.bites = false;
        if let Some(sense) = sense {
            self.hero = sense.hero;
            if self.goal.is_none() {
                self.notice(body.position, sight, sense, solids);
            }
        }
        if self.next_pace < self.time {
            // AIMaxSpeedRandom et AIMaxSpeedRandom_Fly.
            let (u, w) = (self.dice.roll(), &self.wild);
            self.pace = if self.kind.swims() { w.swim * (0.75 + 0.25 * u) } else if self.kind == Kind::Bird { w.fly * (0.5 + 0.5 * u) } else { w.run * (0.75 + 0.4 * u) };
            self.next_pace = self.time + 10.0;
        }
        self.pace = self.gait.unwrap_or(self.pace);
        self.floor = ground;
        if self.kind.swims() {
            self.flying = self.deep.is_some();
        }
        let mut steer = self.decide(body, ground.is_some(), sense, graph, solids);
        if self.rising > self.time || self.turning(body.velocity.0, ground.is_some(), facing_left, moves) {
            steer = Steer::default();
        }
        if self.kind.swims() && !self.flying {
            // Hors de l'eau, il ne peut rien.
            steer = Steer { drop: true, ..Steer::default() };
        }
        steer.walking |= self.hobbled;
        self.push(body, ground, steer);
        let touches = body.step(solids, STEP);
        body.intent.jumping_down = false;
        let ground = footing(&touches);
        self.coast(body);
        ground
    }

    /// L'air ou l'eau freine ce qui vole ou nage, et borne sa vitesse.
    fn coast(&self, body: &mut Body) {
        if self.flying {
            let drag = if self.kind.swims() { 2.0 * self.wild.drag / self.wild.density } else { AIR };
            let slow = 1.0 / (1.0 + STEP * drag);
            body.velocity = (body.velocity.0 * slow, body.velocity.1 * slow);
            let speed = body.velocity.0.hypot(body.velocity.1);
            if speed > self.pace {
                body.velocity = (body.velocity.0 * self.pace / speed, body.velocity.1 * self.pace / speed);
            }
        }
    }

    /// Un pas sous un cavalier : il se tourne avec lui et recule au pas, trotte puis galope. Dans l'eau, il va où on le mène.
    pub fn steer(&mut self, body: &mut Body, ground: Option<Vec2>, facing_left: &mut bool, order: Order, solids: &[Solid], moves: Moves) -> Option<Vec2> {
        self.time += STEP;
        (self.bites, self.floor, self.stuck) = (false, ground, 0.0);
        let (v, mass) = (body.velocity, body.weight() / GRAVITY);
        let mut steer = Steer { way: order.way, lift: order.lift, walking: order.walk || self.hobbled, drop: order.drop, jump: None };
        if self.kind.swims() {
            self.flying = self.deep.is_some();
            self.pace = self.wild.swim;
            self.turning(v.0, true, facing_left, moves);
            steer.drop = false;
        } else {
            (self.turn, *facing_left) = (Turn::No, order.left);
            steer.walking |= (order.way < 0.0) != order.left;
            self.pace = self.wild.sprint;
            if !steer.walking {
                self.effort = if v.0 * order.way < self.wild.run { self.wild.canter } else { self.wild.gallop };
            }
            if order.jump && !order.drop && ground.is_some() && self.next_jump < self.time {
                self.next_jump = self.time + 0.3;
                steer.jump = Some(self.wild.jump * self.wild.force / (mass * SPRING / STEP));
            }
            if !order.jump_held && ground.is_none() && v.1 < 0.0 && self.next_jump < self.time {
                body.velocity.1 *= 0.85;
            }
        }
        let forward = v.0 * steer.way;
        match ground.filter(|_| !self.flying && steer.way != 0.0 && forward >= -2.0) {
            Some((tx, ty)) => {
                // Lancée, elle ne frotte plus : on lui laisse ce que le sol ne lui prenait pas, pente comprise.
                let limit = if steer.walking { self.wild.walk } else { self.pace };
                let gain = if forward >= limit { 0.0 } else { self.effort * self.wild.force * if forward < self.wild.run { PULL } else { PULL / 2.0 } };
                let along = gain.min(mass * (limit - forward).max(0.0) / STEP) * steer.way - body.weight() * ty;
                body.friction = if forward > limit + 2.0 { 1.0 } else { 0.0 };
                body.force = (body.force.0 + along * tx, body.force.1 + along * ty);
                body.intent.airborne = false;
                body.intent.jumping_down |= steer.drop;
                if let Some(height) = steer.jump {
                    body.velocity.1 = 0.0;
                    body.force.1 -= mass * SPRING / STEP * height;
                }
            }
            None => self.push(body, ground, steer),
        }
        self.effort = 1.0;
        let touches = body.step(solids, STEP);
        body.intent.jumping_down = false;
        self.coast(body);
        footing(&touches)
    }

    /// Un pas mené par le joueur : sens de la marche, au pas ou non, et saut (multiple de BaseMovementForce).
    pub fn ride(&mut self, body: &mut Body, ground: Option<Vec2>, facing_left: &mut bool, (way, walking, jump): (f32, bool, Option<f32>), solids: &[Solid], moves: Moves) -> Option<Vec2> {
        self.time += STEP;
        self.pace = self.wild.run;
        let mass = body.weight() / GRAVITY;
        // En plein demi-tour, il ne pousse plus mais peut sauter.
        let way = if self.turning(body.velocity.0, ground.is_some(), facing_left, moves) { 0.0 } else { way };
        let jump = jump.map(|j| j * self.wild.force / (mass * SPRING / STEP));
        self.push(body, ground, Steer { way, lift: 0.0, walking: walking || self.hobbled, jump, drop: false });
        footing(&body.step(solids, STEP))
    }

    /// Demi-tour : chiens et cerfs se ramassent, pivotent, repartent. Vrai pendant ce temps.
    fn turning(&mut self, speed: f32, grounded: bool, facing_left: &mut bool, moves: Moves) -> bool {
        // Les petites bêtes et les poissons sont dessinés tournés vers la gauche.
        let forward = if matches!(self.kind, Kind::Vermin | Kind::Fish) { -speed } else { speed };
        let wrong = forward.abs() > 2.0 && (forward < 0.0) != *facing_left;
        if matches!(self.kind, Kind::Bird | Kind::Vermin | Kind::Fish | Kind::Hippocamp) {
            *facing_left ^= wrong;
            return false;
        }
        match self.turn {
            Turn::No if wrong && grounded => self.turn = Turn::Going(self.time + moves.duration("turn") + 0.1),
            Turn::Going(until) if until < self.time => {
                *facing_left = !*facing_left;
                self.turn = Turn::Coming(self.time + moves.duration("turn-back") + 0.1);
            }
            Turn::Coming(until) if until < self.time => self.turn = Turn::No,
            _ => {}
        }
        self.turn != Turn::No
    }

    fn push(&self, body: &mut Body, ground: Option<Vec2>, steer: Steer) {
        let (w, v) = (&self.wild, body.velocity);
        let mass = body.weight() / GRAVITY;
        if self.flying {
            body.friction = 0.0;
            let stroke = if self.kind.swims() { w.stroke } else { 0.5 };
            let force = |way: f32, v: f32| way * w.force * stroke * if way * v < 0.0 { 2.0 } else { 1.0 };
            let deep = self.deep.unwrap_or(1.0);
            let lift = if ground.is_some() { steer.lift.min(0.0) } else { steer.lift };
            // Près de la surface, il ne monte plus ; au-dessus, il retombe.
            let lift = if deep < 0.8 { lift.max(0.0) } else { lift };
            let borne = if deep > 0.4 { body.weight() } else { 0.0 };
            body.force = (body.force.0 + force(steer.way, v.0), body.force.1 + force(lift, v.1) - borne);
            return;
        }
        // Coincée entre un sol et un mur, une lourde bête se dégage.
        body.friction = if self.stuck > 0.3 { 0.0 } else { 4.0 };
        // Il traverse par dessous les plateformes vers lesquelles il saute.
        body.intent.airborne = ground.is_none();
        body.intent.jumping_down |= steer.drop;
        let forward = v.0 * steer.way;
        match ground {
            Some((tx, ty)) => {
                let limit = if steer.walking { w.walk } else { self.pace };
                let force = if forward < -2.0 && steer.walking {
                    w.force * 2.0
                } else if forward < -8.0 {
                    w.force * w.turn
                } else if forward < limit {
                    w.force * self.effort
                } else {
                    0.0
                };
                // Un pas suffirait à dépasser l'allure voulue : on s'arrête là, frottement compris.
                let force = if forward < limit { force.min(mass * (limit - forward) / STEP + body.weight()) } else { force };
                body.force = (body.force.0 + force * steer.way * tx, body.force.1 + force * steer.way * ty);
            }
            None => {
                let force = w.force * (if forward < -2.0 { 1.0 } else { 0.0 } + if forward < 10.0 { w.air } else { 0.0 });
                body.force.0 += force * steer.way;
            }
        }
        if let Some(height) = steer.jump {
            body.velocity.1 = 0.0;
            body.force.1 -= mass * SPRING / STEP * height;
        }
    }

    /// Il fuit parce qu'on l'a blessé ou effrayé : pour les vérifications.
    pub fn state(&self) -> &'static str {
        match self.mood {
            Mood::Still if self.sitting() => "assis",
            Mood::Still => "au repos",
            Mood::Wander => "en promenade",
            Mood::Scared => "en fuite",
            Mood::Hunt => "en chasse",
            Mood::Seek(_) => "en quête",
            Mood::Return => "sur le retour",
        }
    }

    /// DogAnimation, BirdAnimation, VerminAnimation, UngulateAnimation. `ground` : tangente du sol.
    pub fn animate<'a>(&mut self, animation: &mut Player<'a>, moves: Moves<'a>, body: &Body, ground: Option<Vec2>, facing_left: bool, alive: bool) -> Stance<'a> {
        let (v, w) = (body.velocity, &self.wild);
        let speed = v.0.abs();
        let trot = speed > 1.0;
        let walking = trot && speed <= w.walk * 1.2;
        let stride = speed / if walking { w.walk } else { w.run } / w.scale;
        let species = w.species.as_str();
        let (name, mut pace, mut blend);
        (pace, blend) = (1.0, 0.1);
        if !alive {
            (name, pace) = match self.kind {
                Kind::Dog => ("die01".to_string(), 1.0),
                Kind::Hippocamp => ("idle".to_string(), 0.0),
                _ => ("jump-down".to_string(), 0.0),
            };
            self.fallen += STEP;
        } else {
            match self.kind {
                Kind::Bird => name = if self.flying { "fly" } else if ground.is_none() { "inair" } else if trot { "walk" } else { "idle" }.to_string(),
                Kind::Fish | Kind::Hippocamp => {
                    let speed = v.0.hypot(v.1);
                    let bites = self.kind == Kind::Fish && self.last_bite > self.time - 0.5;
                    (name, pace) = match self.kind {
                        _ if bites => ("feeding".to_string(), 1.0),
                        Kind::Fish if !self.flying => ("idle-flopping".to_string(), 1.0),
                        Kind::Fish if speed > 1.0 => ("swim".to_string(), (speed / w.swim / w.scale).max(0.3)),
                        Kind::Fish => ("idle-bobbing".to_string(), 1.0),
                        _ if speed > 1.0 && self.flying => ("swim".to_string(), (speed / 50.0 / w.scale).max(0.2)),
                        _ => ("idle".to_string(), 1.0),
                    };
                }
                Kind::Vermin => {
                    let gait = if ground.is_none() { "jump" } else if walking { "walk" } else if trot { "run" } else { "idle01" };
                    name = match (species, gait) {
                        ("rat", "jump") => "rat-jumptest".to_string(),
                        ("rat", "idle01") => "rat-walk".to_string(),
                        ("squirrel", "walk") => "squirrel-run".to_string(),
                        _ => format!("{species}-{gait}"),
                    };
                    pace = if trot && ground.is_some() { stride } else if species == "rat" && !trot { 0.1 } else { 1.0 };
                }
                _ => {
                    let deer = species != "horse";
                    (name, pace) = match self.turn {
                        Turn::Going(_) => ("turn".to_string(), 1.0),
                        Turn::Coming(_) => ("turn-back".to_string(), 1.0),
                        _ if self.rising > self.time => ("sit-up".to_string(), 1.0),
                        _ if ground.is_none() => (if v.1 < 0.0 { "jump-up" } else { "jump-down" }.to_string(), 1.0),
                        _ if trot => {
                            let gait = if walking { "walk" } else { "run" };
                            let gait = if !deer && walking && (v.0 < 0.0) != facing_left { "walk-backwards" } else { gait };
                            (if self.kind == Kind::Dog { gait.to_string() } else { format!("{}-{gait}", if deer { "deer" } else { "horse" }) }, stride)
                        }
                        _ if self.sitting() => ("idle-sit".to_string(), 1.0),
                        _ if self.kind == Kind::Ungulate => ("base".to_string(), 1.0),
                        _ => ("idle".to_string(), 1.0),
                    };
                    if name == "turn-back" {
                        blend = 0.0;
                    } else if name == "idle-sit" {
                        blend = 0.5;
                    }
                }
            }
        }
        let mut wanted = moves.find(&name);
        // GestureType : de temps en temps, il broute ou lève la tête.
        if name == "base" {
            match self.gesture {
                Some((i, until)) if until > self.time => wanted = Some(i),
                Some(_) => self.gesture = None,
                None if self.next_gesture < self.time => {
                    let name = ["idle-grazing", "idle-looking"][self.dice.below(2)];
                    self.gesture = moves.find(name).map(|i| (i, self.time + moves.duration(name) + 0.1));
                    self.next_gesture = self.time + moves.duration(name) + 6.0 + self.dice.roll() * 6.0;
                }
                None => {}
            }
        } else {
            self.gesture = None;
        }
        if let Some(i) = wanted {
            animation.transition_to(i, blend);
        }
        // Le corps suit la pente, sauf un oiseau.
        let slope = ground.filter(|_| self.kind != Kind::Bird).map_or(0.0, |(x, y)| y.atan2(x) * 1.05);
        let slope = if slope.abs() > 0.85 { 0.0 } else { slope } * if facing_left { -1.0 } else { 1.0 };
        // Un nageur pique du nez ou se redresse.
        let slope = match self.kind {
            _ if !self.kind.swims() => slope,
            _ if !self.flying || v.0.hypot(v.1) < 1.0 => 0.0,
            Kind::Fish => -v.1.atan2(v.0.abs()) * 0.75,
            _ => v.1.atan2(v.0.abs()),
        };
        self.tilt += (slope - self.tilt) * 0.1;
        let (anim, k, mut local) = animation.update_at(STEP, pace);
        let bones = &anim.keyframes[k].bones;
        if let Some(root) = bones.iter().position(|b| b.parent < 0) {
            local[root].rotation += self.tilt;
        }
        if !alive && self.kind == Kind::Ungulate {
            // Pas de corps articulé : les pattes se dérobent et le ventre touche le sol.
            let u = (self.fallen / COLLAPSE).min(1.0).powi(2);
            for (bone, pose) in bones.iter().zip(&mut local) {
                match bone.name.trim_end_matches("-b") {
                    "thigh" => pose.rotation += 1.1 * u,
                    "bicep" => pose.rotation -= 1.2 * u,
                    "neck" => pose.rotation += 0.9 * u,
                    "hips" => pose.y += 34.0 * u,
                    _ => {}
                }
            }
        }
        let poses: Vec<Pose> = anim.world(k, &local);
        Stance { main: Frame { anim, k, poses }, blend: None }
    }
}

/// Tangente du sol sous lui, vers la droite : au creux d'un V, le côté le plus plat.
pub fn footing(touches: &[Touch]) -> Option<Vec2> {
    let floor = touches.iter().filter(|t| t.normal.1 < -0.3).min_by(|a, b| a.normal.1.total_cmp(&b.normal.1));
    floor.map(|t| (-t.normal.1, t.normal.0))
}

/// Hauteur d'un bond vers un point : plein à vingt-cinq unités.
fn leap(at: Vec2, to: Vec2) -> f32 {
    (distance(at, to) / 25.0 + 0.2).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::{Kind as Matter, Polygon};
    use crate::waypoints::Waypoint;

    fn floor() -> Vec<Solid> {
        vec![Solid { shape: Polygon::rectangle((0.0, 2.0), (400.0, 1.0), 0.0).unwrap(), kind: Matter::Plain, climbable: false, motion: (0.0, 0.0), lift: false, surface: Default::default() }]
    }

    fn graph() -> Graph {
        let p = |id, x: f32, links: &[i32]| Waypoint { id, at: (x, -2.0), links: links.to_vec(), ..Waypoint::default() };
        Graph::new(vec![p(1, -60.0, &[2]), p(2, 0.0, &[1, 3]), p(3, 60.0, &[2])])
    }

    fn run(beast: &mut Beast, sense: Sense, seconds: f32) -> (Body, u32) {
        let (solids, graph) = (floor(), graph());
        let mut body = Body::character((0.0, 0.0), 3.0, 3.0, 0.375).unwrap();
        let (mut ground, mut left, mut bites) = (None, false, 0);
        for _ in 0..(seconds / STEP) as usize {
            ground = beast.live(&mut body, ground, &mut left, beast.wild.hunts.then_some(70.0), Some(&sense), &graph, &solids, Moves { anims: &[], names: &[] });
            bites += u32::from(beast.bites);
        }
        (body, bites)
    }

    fn sense(x: f32, noise: f32) -> Sense {
        Sense { hero: (x, 0.0), alive: true, noise, threat: false, hostile: false }
    }

    fn wild() -> Wild {
        Wild { force: 2700.0, run: 35.0, timid: true, ..Wild::default() }
    }

    #[test]
    fn il_entend_courir_mais_pas_marcher() {
        let mut quiet = Beast::new(Kind::Dog, wild(), "STATIONARY", (0.0, 0.0), 1);
        assert!(run(&mut quiet, sense(8.0, 0.0), 2.0).0.position.0.abs() < 0.5 && quiet.state() == "au repos");
        let mut scared = Beast::new(Kind::Dog, wild(), "STATIONARY", (0.0, 0.0), 1);
        let (body, bites) = run(&mut scared, sense(8.0, 23.0), 1.5);
        assert!(body.position.0.abs() > 5.0 && bites == 0, "{:?} {}", body.position, scared.state());
    }

    #[test]
    fn il_fonce_et_mord() {
        let mut dog = Beast::new(Kind::Dog, Wild { hunts: true, ..wild() }, "WANDER", (0.0, 0.0), 1);
        let (_, bites) = run(&mut dog, sense(40.0, 0.0), 6.0);
        assert!((1..=3).contains(&bites), "{bites} {}", dog.state());
    }

    #[test]
    fn un_oiseau_tient_en_l_air() {
        let mut bird = Beast::new(Kind::Bird, Wild { force: 300.0, fly: 25.0, timid: true, ..Wild::default() }, "WANDER", (0.0, 0.0), 3);
        let (body, _) = run(&mut bird, sense(500.0, 0.0), 8.0);
        assert!(body.position.1 < 1.0 && body.velocity.0.hypot(body.velocity.1) <= 25.0, "{:?}", body.position);
    }
}
