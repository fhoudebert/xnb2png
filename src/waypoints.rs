//! Points de passage des niveaux (Editor\waypoint) et chemins entre eux (AI.GetWaypointList).
use crate::physics::{Kind, Solid, Vec2};
use std::collections::{BinaryHeap, HashMap};

/// On ne rejoint le réseau que par un point à moins de cinquante unités.
const NEAR: f32 = 50.0;

#[derive(Clone, Default, Debug)]
pub struct Waypoint {
    pub id: i32,
    pub at: Vec2,
    /// Identifiants joints, puis ceux qu'on n'atteint qu'en sautant ou en grimpant.
    pub links: Vec<i32>,
    pub jumps: Vec<i32>,
    pub climbs: Vec<i32>,
    pub flying: bool,
    pub water: bool,
    /// Il faut savoir grimper, ou sauter de soi-même.
    pub hard: bool,
    pub auto_jump: bool,
    /// Refuge des personnages effrayés.
    pub refuge: bool,
    pub no_wandering: bool,
}

/// Qui cherche son chemin.
#[derive(Clone, Copy)]
pub struct Walker {
    pub flies: bool,
    pub jumps: bool,
    /// Il prend aussi les échelles et les corniches.
    pub climbs: bool,
    /// Poisson : il ne connaît que les points sous l'eau.
    pub swims: bool,
}

#[derive(Default)]
pub struct Graph {
    pub points: Vec<Waypoint>,
    /// (point joint, en sautant) de chaque point ; les liens à gravir n'y sont pas.
    ways: Vec<Vec<(usize, bool)>>,
    /// Points que l'on joint en grimpant.
    rungs: Vec<Vec<usize>>,
}

pub fn distance(a: Vec2, b: Vec2) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Rien d'infranchissable entre deux points ?
pub fn clear(solids: &[Solid], a: Vec2, b: Vec2) -> bool {
    !solids.iter().any(|s| s.kind == Kind::Plain && s.shape.crossed(a, b))
}

/// Ordre d'un tas : la plus petite note d'abord.
struct Open(f32, usize);

impl PartialEq for Open {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Open {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.0.total_cmp(&self.0)
    }
}

impl Graph {
    pub fn new(points: Vec<Waypoint>) -> Graph {
        let ranks: HashMap<i32, usize> = points.iter().enumerate().map(|(i, p)| (p.id, i)).collect();
        let ways = points.iter().map(|p| {
            let links = p.links.iter().filter(|l| !p.climbs.contains(l)).filter_map(|l| Some((*ranks.get(l)?, p.jumps.contains(l))));
            links.filter(|(to, _)| points[*to].flying == p.flying).collect()
        });
        let ways = ways.collect();
        let rungs = points.iter().map(|p| p.links.iter().filter(|l| p.climbs.contains(l)).filter_map(|l| ranks.get(l).copied()).collect()).collect();
        Graph { ways, rungs, points }
    }

    pub fn ways(&self, i: usize) -> &[(usize, bool)] {
        &self.ways[i]
    }

    /// Va-t-on de `from` à `to` en sautant ?
    pub fn leaps(&self, from: usize, to: usize) -> bool {
        self.ways[from].iter().any(|(i, jump)| *i == to && *jump)
    }

    /// Faut-il grimper pour aller de `from` à `to` ?
    pub fn climbs(&self, from: usize, to: usize) -> bool {
        self.rungs[from].contains(&to) || (!self.leaps(from, to) && self.steep(from, to))
    }

    /// Points d'un oiseau : ceux du ciel, s'il y en a.
    fn skyward(&self, flies: bool) -> bool {
        flies && self.points.iter().any(|p| p.flying)
    }

    /// Un mur plus qu'une pente : à pattes, on ne le gravit pas. Le jeu s'y laisse prendre.
    fn steep(&self, from: usize, to: usize) -> bool {
        let (a, b) = (self.points[from].at, self.points[to].at);
        a.1 - b.1 > 4.0 && a.1 - b.1 > (b.0 - a.0).abs()
    }

    /// CanUseWaypoint.
    fn usable(&self, i: usize, who: Walker) -> bool {
        let p = &self.points[i];
        if who.swims {
            return p.water;
        }
        p.flying == self.skyward(who.flies) && !p.water && (who.flies || who.climbs || (!p.hard && (who.jumps || !p.auto_jump)))
    }

    pub fn open(&self, who: Walker) -> impl Iterator<Item = usize> + '_ {
        (0..self.points.len()).filter(move |i| self.usable(*i, who))
    }

    /// Le point le plus proche en ligne droite, les écarts de hauteur comptant quatre fois.
    fn entry(&self, at: Vec2, who: Walker, solids: &[Solid], weight: f32) -> Option<usize> {
        let mut near: Vec<(f32, usize)> = self.open(who).filter(|i| distance(self.points[*i].at, at) < NEAR).map(|i| {
            let p = self.points[i].at;
            ((p.0 - at.0).hypot((p.1 - at.1) * weight), i)
        }).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.into_iter().map(|(_, i)| i).find(|i| clear(solids, at, self.points[*i].at))
    }

    /// Points à suivre de `from` vers `goal`. Si l'on ne peut y aller, le chemin mène au plus près.
    pub fn route(&self, from: Vec2, goal: Vec2, who: Walker, solids: &[Solid]) -> Vec<usize> {
        let Some(start) = self.entry(from, who, solids, 4.0) else { return vec![] };
        let end = self.entry(goal, who, solids, 1.0);
        let mut cost = vec![f32::INFINITY; self.points.len()];
        let mut back = vec![usize::MAX; self.points.len()];
        let mut open = BinaryHeap::from([Open(0.0, start)]);
        cost[start] = 0.0;
        let mut best = start;
        while let Some(Open(score, i)) = open.pop() {
            if score > cost[i] {
                continue;
            }
            if distance(self.points[i].at, goal) < distance(self.points[best].at, goal) {
                best = i;
            }
            if Some(i) == end {
                best = i;
                break;
            }
            let rungs = self.rungs[i].iter().filter(|_| who.climbs).map(|to| (*to, true));
            for (to, _) in self.ways[i].iter().copied().chain(rungs).filter(|(to, jump)| self.usable(*to, who) && (who.flies || who.climbs || *jump || !self.steep(i, *to))) {
                let total = score + distance(self.points[i].at, self.points[to].at);
                if total < cost[to] {
                    (cost[to], back[to]) = (total, i);
                    open.push(Open(total, to));
                }
            }
        }
        let mut path = vec![best];
        while let Some(&i) = path.last().filter(|i| back[**i] != usize::MAX) {
            path.push(back[i]);
        }
        path.reverse();
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph() -> Graph {
        let p = |id, x: f32, y: f32, links: &[i32]| Waypoint { id, at: (x, y), links: links.to_vec(), ..Waypoint::default() };
        let mut points = vec![p(1, 0.0, 0.0, &[2, 3]), p(2, 20.0, 0.0, &[1, 4]), p(3, 0.0, -30.0, &[1, 4]), p(4, 40.0, 0.0, &[2, 3]), p(5, 60.0, 0.0, &[4])];
        points[1].jumps = vec![4];
        points.push(Waypoint { flying: true, ..p(6, 10.0, -5.0, &[1]) });
        Graph::new(points)
    }

    #[test]
    fn chemin_le_plus_court() {
        let g = graph();
        let walker = Walker { flies: false, jumps: true, climbs: false, swims: false };
        let ids = |path: Vec<usize>| path.into_iter().map(|i| g.points[i].id).collect::<Vec<_>>();
        assert_eq!(ids(g.route((1.0, 0.0), (41.0, 0.0), walker, &[])), [1, 2, 4]);
        // Aucun lien ne mène au dernier point : on s'arrête au plus près.
        assert_eq!(ids(g.route((1.0, 0.0), (61.0, 0.0), walker, &[])), [1, 2, 4]);
        assert!(g.leaps(1, 3) && !g.leaps(0, 1));
        // Un oiseau s'en tient au ciel.
        assert_eq!(ids(g.route((1.0, 0.0), (41.0, 0.0), Walker { flies: true, jumps: true, climbs: false, swims: false }, &[])), [6]);
    }
}
