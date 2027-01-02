//! Personnages qui marchent vers un but, accompagnent le joueur ou se promènent
//! (StateBehavoir à GoToObjectID, AIFollowState, AIWanderState et UseWaypoints d'AI.cs).
use crate::level::{child, number as value, text as word};
use crate::loot::Dice;
use crate::physics::{Solid, Vec2, GRAVITY, STEP};
use crate::story::{Event, Gate};
use crate::waypoints::{clear, distance, Graph, Walker};
use roxmltree::Node;

/// But que l'histoire donne à un personnage.
#[derive(Clone, PartialEq, Debug)]
pub struct Errand {
    pub gate: Gate,
    /// AIState où il prend ; vide : tous. notAIState : ceux qui l'excluent.
    pub moods: Vec<String>,
    pub never: Vec<String>,
    /// Étiquette ou identifiant.
    pub goal: String,
    pub stop: f32,
    pub walk: bool,
    /// RemoveOnGoToHit : arrivé, il quitte le niveau.
    pub remove: bool,
    /// GoToHitLookDirection : arrivé, il regarde à gauche (-) ou à droite.
    pub look: f32,
    /// PlayerRange : il n'avance que si le joueur est aussi près ; PlayerRangeOff : et s'arrête au-delà.
    pub range: Option<(Vec2, Vec2)>,
    /// Part de santé entre lesquelles il prend.
    pub health: (f32, f32),
    pub arrive: Option<Event>,
}

pub(crate) fn says(node: Node, name: &str) -> bool {
    word(node, name).map(str::trim) == Some("true")
}

pub(crate) fn words(node: Node, name: &str) -> Vec<String> {
    word(node, name).map_or_else(Vec::new, |t| t.split_whitespace().map(str::to_string).collect())
}

impl Errand {
    /// Ceux d'une fiche, dans l'ordre : le dernier possible l'emporte.
    pub fn list(root: Node) -> Vec<Errand> {
        let pair = |n: Node, name| child(n, name).map(|p| (value(p, "X"), value(p, "Y")));
        let read = |n: Node| {
            let range = pair(n, "PlayerRange").map(|r| (r, pair(n, "PlayerRangeOff").unwrap_or(r)));
            let part = |name, default| Some(value(n, name)).filter(|v| *v > 0.0).map_or(default, |v| v / 100.0);
            Some(Errand {
                gate: Gate::read(n),
                moods: words(n, "AIState"),
                never: words(n, "notAIState"),
                goal: word(n, "GoToObjectID")?.trim().to_string(),
                stop: Some(value(n, "GoToStopDistance")).filter(|d| *d > 0.0).unwrap_or(5.0),
                walk: says(n, "ForceWalk"),
                remove: says(n, "RemoveOnGoToHit"),
                look: child(n, "GoToHitLookDirection").map_or(0.0, |p| value(p, "X")),
                range,
                health: (part("MinHealthPercent", 0.0), part("MaxHealthPercent", f32::MAX)),
                arrive: child(n, "EventOnGoToHit").map(Event::read).filter(|e| !e.is_idle()),
            })
        };
        root.descendants().filter(|n| n.has_tag_name("StateBehavoir")).filter_map(read).collect()
    }
}

/// CharacterAction qui fait suivre le joueur.
#[derive(Clone, PartialEq, Debug)]
pub struct Follow {
    pub gate: Gate,
    /// FocusDistance, et FocusLostDistance une fois qu'il suit.
    pub within: f32,
    pub lost: f32,
    /// FollowMinDistance et FollowRunDistance.
    pub near: f32,
    pub run: f32,
    /// IgnoreWalls : aucun mur ne lui cache le joueur.
    pub keen: bool,
}

impl Follow {
    pub fn list(root: Node) -> Vec<Follow> {
        let read = |n: Node| {
            let player = words(n, "AIType").iter().any(|w| w == "PLAYER");
            let number = |name, default| word(n, name).and_then(|t| t.trim().parse().ok()).unwrap_or(default);
            let within = number("FocusDistance", 20.0);
            (player && word(n, "OnFocusAIState").map(str::trim) == Some("FOLLOW")).then(|| Follow {
                gate: Gate::read(n),
                within,
                lost: number("FocusLostDistance", 30.0_f32).max(within),
                near: number("FollowMinDistance", 10.0),
                run: if says(n, "WalkTo") { f32::MAX } else { number("FollowRunDistance", 40.0) },
                keen: says(n, "IgnoreWalls") || says(n, "IgnoreWallsToFirstFind"),
            })
        };
        root.descendants().filter(|n| n.has_tag_name("CharacterAction")).filter_map(read).collect()
    }
}

/// Ce que font les jambes pendant un pas.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Stride {
    Stay,
    /// Vers la gauche (-1) ou la droite.
    Go(f32),
    /// Vitesse d'un saut qui mène au point suivant.
    Leap(Vec2),
    /// Position sur une échelle, une corniche, ou là où la marche ne passe pas.
    Climb(Vec2),
}

const HUMAN: Walker = Walker { flies: false, jumps: true, climbs: true, swims: false };
const CLIMB_SPEED: f32 = 10.0;

pub struct Legs {
    time: f32,
    /// But du chemin calculé, et points qui restent à passer.
    goal: Option<Vec2>,
    path: Vec<usize>,
    last: Option<usize>,
    retry: f32,
    /// Depuis quand il n'avance plus.
    stuck: f32,
    climb: Option<Vec2>,
    /// Promenade : point d'attache, but et prochain départ.
    stroll: Option<(usize, Vec2, f32)>,
    lost: bool,
    dice: Dice,
}

impl Legs {
    pub fn new(seed: i32) -> Legs {
        Legs { time: 0.0, goal: None, path: vec![], last: None, retry: 0.0, stuck: 0.0, climb: None, stroll: None, lost: false, dice: Dice::new(seed.unsigned_abs().into()) }
    }

    /// Aucun chemin ne part d'ici.
    pub fn lost(&self) -> bool {
        self.lost
    }

    /// Bloqué depuis ce temps, en secondes.
    pub fn stuck(&self) -> f32 {
        self.stuck
    }

    /// Un pas vers `goal`. `slow` : il n'avance pas.
    /// `forced` : coincé, il passe quand même ; sinon il faut que rien ne le sépare du point suivant.
    pub fn toward(&mut self, at: Vec2, grounded: bool, slow: bool, forced: bool, goal: Vec2, graph: &Graph, solids: &[Solid]) -> Stride {
        self.time += STEP;
        if let Some(to) = self.climb {
            let far = distance(at, to);
            if far <= CLIMB_SPEED * STEP {
                self.climb = None;
                self.pass();
                return Stride::Climb(to);
            }
            let u = CLIMB_SPEED * STEP / far;
            return Stride::Climb((at.0 + (to.0 - at.0) * u, at.1 + (to.1 - at.1) * u));
        }
        self.stuck = if slow && grounded { self.stuck + STEP } else { 0.0 };
        // Le but a bougé, ou le chemin est épuisé loin de lui.
        let moved = self.goal.is_none_or(|g| distance(g, goal) > 8.0);
        if moved || (self.path.is_empty() && distance(at, goal) > 15.0 && self.retry < self.time) {
            (self.goal, self.last, self.retry) = (Some(goal), None, self.time + 2.0);
            self.path = graph.route(at, goal, HUMAN, solids);
            // Un point que rien ne relie aux autres ne mène nulle part : droit au but.
            self.lost = matches!(self.path[..], [only] if graph.ways(only).is_empty());
            if self.lost {
                self.path.clear();
            }
            // Le premier point est parfois derrière lui.
            if let [first, second, ..] = self.path[..] {
                let (a, b) = (graph.points[first].at, graph.points[second].at);
                if distance(at, b) < distance(a, b) && (at.1 - b.1).abs() < 5.0 && !graph.leaps(first, second) && !graph.climbs(first, second) && clear(solids, at, b) {
                    self.path.remove(0);
                }
            }
        }
        let side = |x: f32| if (x - at.0).abs() < 1.0 { Stride::Stay } else { Stride::Go((x - at.0).signum()) };
        let Some(&next) = self.path.first() else { return side(goal.0) };
        let to = graph.points[next].at;
        if (to.0 - at.0).abs() < 2.0 && (to.1 - at.1).abs() < 6.0 && grounded {
            self.pass();
            return side(to.0);
        }
        if let Some(last) = self.last.filter(|_| grounded) {
            if graph.climbs(last, next) {
                self.climb = Some(to);
            } else if graph.leaps(last, next) {
                return Stride::Leap(leap(at, to));
            }
        }
        if self.stuck > 1.0 {
            self.stuck = 0.0;
            if forced || clear(solids, at, to) {
                self.climb = Some(to);
            } else {
                // Une porte, un mur : il renonce, et cherchera de nouveau.
                (self.path, self.goal, self.retry) = (vec![], Some(goal), self.time + 3.0);
                return Stride::Stay;
            }
        }
        side(to.0)
    }

    fn pass(&mut self) {
        if !self.path.is_empty() {
            self.last = Some(self.path.remove(0));
        }
    }

    /// AIScaredState : un refuge du niveau, ou à défaut un point au hasard, loin de `threat`.
    pub fn refuge(&mut self, at: Vec2, threat: Vec2, graph: &Graph) -> Option<Vec2> {
        let away = |p: Vec2| distance(p, at) < 200.0 && distance(p, threat) > distance(at, threat).min(25.0) && (p.0 - at.0) * (threat.0 - at.0) <= 0.0;
        let all: Vec<usize> = graph.open(HUMAN).filter(|i| distance(graph.points[*i].at, at) > 12.0 && away(graph.points[*i].at)).collect();
        let havens: Vec<usize> = all.iter().copied().filter(|i| graph.points[*i].refuge).collect();
        let list = if havens.is_empty() { all } else { havens };
        (!list.is_empty()).then(|| graph.points[list[self.dice.below(list.len())]].at)
    }

    pub fn roll(&mut self) -> f32 {
        self.dice.roll()
    }

    /// AIWanderState : du point d'attache vers un voisin et retour, avec des pauses.
    pub fn wander(&mut self, at: Vec2, graph: &Graph) -> Stride {
        self.time += STEP;
        let Some((from, goal, next)) = self.stroll else {
            let near = graph.open(HUMAN).filter(|i| !graph.ways(*i).is_empty() && !graph.points[*i].no_wandering && distance(graph.points[*i].at, at) < 30.0);
            let from = near.min_by(|a, b| distance(graph.points[*a].at, at).total_cmp(&distance(graph.points[*b].at, at)));
            // Sans point proche, il reste où il est.
            self.stroll = Some((from.unwrap_or(usize::MAX), at, self.time + self.dice.roll() * 4.0));
            return Stride::Stay;
        };
        if from != usize::MAX && (next < self.time - 10.0 || ((at.0 - goal.0).abs() < 2.5 && next < self.time)) {
            let flat = |to: usize| (graph.points[to].at.1 - graph.points[from].at.1).abs() < 12.0;
            let ways: Vec<usize> = graph.ways(from).iter().filter(|(to, jump)| !jump && flat(*to) && !graph.points[*to].no_wandering).map(|w| w.0).collect();
            if !ways.is_empty() {
                let (a, b) = (graph.points[from].at.0, graph.points[ways[self.dice.below(ways.len())]].at.0);
                let x = a + (b - a) * self.dice.roll();
                if (x - at.0).abs() >= 5.0 {
                    self.stroll = Some((from, (x, at.1), self.time + 4.0 + self.dice.roll() * 3.0));
                }
            }
        }
        if (goal.0 - at.0).abs() < 2.0 { Stride::Stay } else { Stride::Go((goal.0 - at.0).signum()) }
    }
}

/// Vitesse qui mène de `at` à `to` en passant un peu au-dessus du plus haut des deux.
fn leap(at: Vec2, to: Vec2) -> Vec2 {
    let rise = (at.1 - to.1).max(0.0) + 3.0;
    let up = (2.0 * GRAVITY * rise).sqrt();
    let time = up / GRAVITY + (2.0 * (rise + to.1 - at.1).max(0.0) / GRAVITY).sqrt();
    (((to.0 - at.0) / time).clamp(-45.0, 45.0), -up)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::{Body, Kind, Polygon};
    use crate::waypoints::Waypoint;

    fn solid(x: f32, y: f32, w: f32, h: f32) -> Solid {
        Solid { shape: Polygon::rectangle((x, y), (w, h), 0.0).unwrap(), kind: Kind::Plain, climbable: false, motion: (0.0, 0.0), lift: false, surface: Default::default() }
    }

    /// Sol, trou à sauter, puis une corniche où mène une échelle.
    #[test]
    fn marche_saute_et_grimpe() {
        let solids = [solid(0.0, 1.0, 40.0, 2.0), solid(50.0, 1.0, 40.0, 2.0), solid(75.0, -19.0, 20.0, 2.0)];
        let p = |id, x: f32, y: f32, links: &[i32]| Waypoint { id, at: (x, y), links: links.to_vec(), ..Waypoint::default() };
        let mut points = vec![p(1, 0.0, -4.0, &[2]), p(2, 18.0, -4.0, &[1, 3]), p(3, 33.0, -4.0, &[2, 4]), p(4, 62.0, -4.0, &[3, 5]), p(5, 70.0, -24.0, &[4])];
        points[1].jumps = vec![3];
        points[3].climbs = vec![5];
        let graph = Graph::new(points);
        let mut body = Body::character((-5.0, -3.7), 3.5, 7.25, 0.25).unwrap();
        let (mut legs, mut ground) = (Legs::new(1), true);
        let (mut leapt, mut climbed) = (false, false);
        for _ in 0..1800 {
            match legs.toward(body.position, ground, body.velocity.0.abs() < 0.5, false, (76.0, -24.0), &graph, &solids) {
                Stride::Go(way) if ground && body.velocity.0 * way < 12.0 => body.force.0 += 4465.0 * way,
                Stride::Leap(v) => (body.velocity, leapt) = (v, true),
                Stride::Climb(to) => {
                    (body.position, body.velocity, climbed) = (to, (0.0, 0.0), true);
                    continue;
                }
                _ => {}
            }
            ground = body.step(&solids, STEP).iter().any(|t| t.normal.1 < -0.3);
        }
        assert!(leapt && climbed && (body.position.0 - 76.0).abs() < 2.0 && body.position.1 < -20.0, "{:?} {leapt} {climbed}", body.position);
    }

    #[test]
    fn lit_les_buts_d_une_fiche() {
        let xml = "<C><CharacterActions><CharacterAction><AIType>PLAYER NPC</AIType><OnFocusAIState>FOLLOW</OnFocusAIState><FocusDistance>40</FocusDistance><WalkTo>true</WalkTo></CharacterAction></CharacterActions>
            <StateBehavoirs><StateBehavoir><AIState>RETURN</AIState></StateBehavoir><StateBehavoir><GoToObjectID>porte</GoToObjectID><IsTriggered>fuir</IsTriggered><RemoveOnGoToHit>true</RemoveOnGoToHit></StateBehavoir></StateBehavoirs></C>";
        let doc = roxmltree::Document::parse(xml).unwrap();
        let (errands, follows) = (Errand::list(doc.root_element()), Follow::list(doc.root_element()));
        assert!(errands.len() == 1 && errands[0].goal == "porte" && errands[0].remove && errands[0].stop == 5.0);
        assert!(errands[0].gate.open(|w| w == "fuir") && !errands[0].gate.open(|_| false));
        assert!(follows.len() == 1 && follows[0].lost == 40.0 && follows[0].run == f32::MAX);
    }
}
