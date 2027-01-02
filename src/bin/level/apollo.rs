//! Scénario d'Apollon (Apollo.cs) : la fête, le cachot, Daphné, les chevaux du Soleil et le combat dans le noir.
use super::{Keep, Scene};
use std::path::Path;
use xnb2png::crowd::Crowd;
use xnb2png::game::Play;
use xnb2png::inventory::{Tab, Ware};
use xnb2png::physics::{Vec2, STEP};
use xnb2png::waypoints::{clear, distance, Walker};
use xnb2png::level::UNIT;

const APOLLO: &str = "apollo\\apollo";
const DAPHNE: &str = "apollo\\daphne";
/// Durée de la présentation d'Apollon.
const SHOW: f32 = 6.0;
/// Maxspeed_Fly.
const FLY: f32 = 25.0;

pub struct Sun {
    /// Présentation en cours, et depuis quand la flèche d'Apollon a touché le joueur.
    show: f32,
    threat: f32,
    struck: Option<f32>,
    /// NextOnGround, OnGroundTime, NextHealthTransport et NextTransport.
    ground: f32,
    ground_until: f32,
    gate: f32,
    gate_after: f32,
    /// Vers où il vole.
    goal: Option<Vec2>,
    /// Où il était il y a une seconde, et quand on l'a noté.
    track: (Vec2, f32),
    /// Il est mort, et la lumière revient.
    over: bool,
    /// Portée de la lumière qu'il porte.
    glare: f32,
}

impl Default for Sun {
    fn default() -> Self {
        Sun { show: 0.0, threat: 0.0, struck: None, ground: 75.0, ground_until: 0.0, gate: 95.0, gate_after: 0.0, goal: None, track: ((0.0, 0.0), 0.0), over: false, glare: 14.0 }
    }
}

impl Scene {
    pub(super) fn stage_apollo(&mut self, name: &str, play: &mut Play, crowd: Option<&mut Crowd>, keep: &mut Keep) {
        let Some(crowd) = crowd else { return };
        let knows = |scene: &Scene, keep: &Keep, word: &str| scene.story.holds(&keep.saga, None, word);
        let here = play.body.position;
        // La lumière du Soleil protège ses gardes : un trait de feu les relie à leur lampe.
        let links = crowd.sunlight(&self.level.lamps(), &self.level.solids);
        let beat = (self.since * 12.0).floor() != ((self.since - STEP) * 12.0).floor();
        for (from, to) in links.into_iter().filter(|(a, _)| beat && (a.0 - here.0).abs() < 50.0 && (a.1 - here.1).abs() < 30.0) {
            let steps = (distance(from, to) / 1.5).ceil();
            for i in 0..=steps as i32 {
                let u = i as f32 / steps;
                self.particles.trigger("background-invuln-fire", (from.0 + (to.0 - from.0) * u, from.1 + (to.1 - from.1) * u), None);
            }
        }
        match name {
            "apollo" => {
                if knows(self, keep, "apollo-cutscene") && self.show_off(crowd) {
                    return;
                }
                if knows(self, keep, "Apollo-Attacking") {
                    self.knock_out(play, keep);
                }
            }
            "apollo-dungeon" if self.level.blown() => self.level.erase("blastdoor"),
            "apollo-garden" => {
                let Some((at, health, most)) = crowd.vitals(DAPHNE) else { return };
                if health < most * 0.9 && self.shots.burst("daphne-water", at, 7.0) {
                    let next = ["daphne1", "daphne2", "daphne3"].into_iter().find(|w| !knows(self, keep, w));
                    if let Some(word) = next {
                        self.story.add(&mut keep.saga, word);
                    }
                    crowd.mend(DAPHNE, 25.0);
                    self.particles.trigger("impact-splash", at, None);
                }
                if crowd.vitals(DAPHNE).is_some_and(|(_, h, most)| h > most * 0.9) && !knows(self, keep, "DaphneWatered") {
                    self.story.add(&mut keep.saga, "DaphneWatered");
                }
                if knows(self, keep, "DaphneWatered") {
                    if let Some(exit) = self.level.place("ExitDoor") {
                        crowd.exile("guard", exit);
                    }
                }
            }
            "apollo-stables" => {
                let freed: Vec<bool> = (1..=4).map(|n| knows(self, keep, &format!("horse{n}"))).collect();
                for n in (1..=4).filter(|n| freed[n - 1]) {
                    let Some(who) = crowd.called(&format!("h{n}")) else { continue };
                    if let Some((_, at, _)) = crowd.face(who) {
                        self.level.shove(at, 9.0);
                    }
                    if !self.story.holds(&keep.saga, Some(who), "Unchained") {
                        self.story.brief(who, "Unchained");
                        self.heeded = self.story.turn.wrapping_sub(1);
                    }
                }
                if freed.iter().all(|f| *f) && !knows(self, keep, "SolarSteeds") {
                    self.story.add(&mut keep.saga, "SolarSteeds");
                }
            }
            "apollo-upperpalace" if knows(self, keep, "ApolloNoLights") => self.eclipse(play, crowd),
            _ => {}
        }
    }

    /// La caméra va voir Apollon jouer de la lyre ; vrai tant qu'elle y est.
    fn show_off(&mut self, crowd: &Crowd) -> bool {
        if self.sun.show >= SHOW {
            return false;
        }
        self.sun.show += STEP;
        let on = self.sun.show < SHOW;
        self.frozen = on;
        if let Some((_, at, _)) = crowd.called("apollo1").and_then(|id| crowd.face(id)).filter(|_| on) {
            self.look_at(at);
        }
        on
    }

    /// Dirige la caméra vers ce point ; elle revient d'elle-même quand on cesse.
    pub(super) fn look_at(&mut self, at: Vec2) {
        let (x, y) = (at.0 * UNIT, at.1 * UNIT);
        let (gx, gy) = if self.gaze.1 > 0.0 { self.gaze.0 } else { (x, y) };
        self.gaze = ((gx + (x - gx) * 0.08, gy + (y - gy) * 0.08), (self.gaze.1 + 3.0 * STEP).min(1.0));
    }

    /// CutSceneArrow : sa flèche assomme le joueur, qui se réveille au cachot, dépouillé.
    fn knock_out(&mut self, play: &mut Play, keep: &mut Keep) {
        self.frozen = true;
        if self.talking.is_some() {
            return;
        }
        self.sun.threat += STEP;
        let hit = play.fighter.time - play.fighter.last_hit < self.sun.threat;
        if self.sun.struck.is_none() && !hit && self.sun.threat < 4.0 {
            return;
        }
        let time = *self.sun.struck.get_or_insert(0.0);
        if time == 0.0 {
            play.push = (if play.facing_left() { 9000.0 } else { -9000.0 }, -9000.0);
        }
        self.sun.struck = Some(time + STEP);
        play.fighter.health = play.fighter.health.max(1.0);
        play.strike_pose("prone-back-inair");
        self.shade = ((time - 0.5) / 1.5).clamp(0.0, 1.0);
        if time > 2.2 && self.exit.is_none() {
            // Armures, leçons et souvenirs lui restent.
            let taken = keep.bag.stacks.iter().filter(|s| !s.ware.hands && matches!(s.ware.tab, Tab::Weapon | Tab::Shield | Tab::Arrows | Tab::Bombs | Tab::Item));
            let taken: Vec<(String, Vec<f32>)> = taken.map(|s| (s.ware.classfile.clone(), s.strengths.clone())).collect();
            for (classfile, strengths) in &taken {
                keep.bag.remove(classfile, strengths.len());
            }
            keep.seized.extend(taken);
            self.story.drop_level("Apollo-Attacking");
            self.frozen = false;
            self.leave("Apollo-dungeon", "start");
        }
    }

    /// Le coffre du cachot rend ce qu'Apollon avait pris.
    pub(super) fn give_back(&mut self, content: &Path, keep: &mut Keep) {
        self.story.add(&mut keep.saga, "Dungeon-items");
        if keep.seized.is_empty() {
            return self.say("Empty");
        }
        for (classfile, strengths) in std::mem::take(&mut keep.seized) {
            let Some((ware, _)) = Ware::load(content, &classfile) else { continue };
            for strength in strengths {
                keep.bag.take_back(ware.clone(), strength);
            }
        }
        self.redress = true;
        self.say("You have recovered your items");
    }

    /// Les lumières éteintes, il vole ; de temps à autre il se pose, ou passe par un portail.
    fn eclipse(&mut self, play: &mut Play, crowd: &mut Crowd) {
        let Some((at, health, most)) = crowd.vitals(APOLLO) else { return };
        if health <= 0.0 {
            self.level.paint("darkness", false, false);
            if !std::mem::replace(&mut self.sun.over, true) {
                crowd.soar(APOLLO, None);
                self.level.extinguish();
                self.level.beacon(None);
            }
            return;
        }
        self.level.paint("darkness", true, false);
        // Apollo-hydra n'éclaire que lorsqu'il tend son arc.
        self.sun.glare += ((if crowd.charging(APOLLO) { 75.0 } else { 14.0 }) - self.sun.glare) * 0.1;
        self.level.beacon(Some((at, self.sun.glare)));
        let (here, fit) = (play.body.position, health / most * 100.0);
        let near = distance(at, here) < 20.0;
        if near && fit < self.sun.ground && self.sun.ground_until <= self.since {
            self.sun.ground_until = self.since + 10.0;
            self.sun.ground -= 20.0;
            if let Some(who) = crowd.whose(APOLLO) {
                self.story.brief(who, "ApolloOnGround");
            }
        }
        if near && (self.sun.ground_until > self.since || play.fighter.health < 20.0) {
            return crowd.soar(APOLLO, None);
        }
        let hurt = crowd.since_hit(APOLLO);
        let spots = || self.level.paths.points.iter().filter(|p| p.flying).map(|p| p.at);
        if hurt < 1.0 && fit < self.sun.gate && self.sun.gate_after <= self.since {
            let all: Vec<Vec2> = spots().filter(|p| distance(*p, at) > 20.0).collect();
            if !all.is_empty() {
                let to = all[self.dice.below(all.len())];
                for spot in [at, to] {
                    self.particles.trigger("divine-gateopen", spot, None);
                }
                crowd.relocate(APOLLO, to);
                (self.sun.gate, self.sun.gate_after, self.sun.goal) = (self.sun.gate - 13.0, self.since + 10.0, None);
                return;
            }
        }
        // Arrêté par un pilier, il repart d'un point de vol voisin.
        let mut caught = false;
        if self.since - self.sun.track.1 > 1.0 {
            caught = distance(self.sun.track.0, at) < 1.5;
            self.sun.track = (at, self.since);
        }
        if caught {
            let links: Vec<Vec2> = spots().filter(|p| (5.0..70.0).contains(&distance(*p, at))).collect();
            self.sun.goal = (!links.is_empty()).then(|| links[self.dice.below(links.len())]);
        } else if distance(at, here) > 50.0 {
            // Sa proie s'éloigne : il la suit de point en point.
            if self.sun.goal.is_none_or(|g| distance(g, at) < 5.0) {
                let way = self.level.paths.route(at, here, Walker { flies: true, jumps: false, climbs: false, swims: false }, &self.level.solids);
                self.sun.goal = way.into_iter().map(|i| self.level.paths.points[i].at).find(|p| distance(*p, at) > 5.0);
            }
        } else if self.sun.goal.is_none_or(|g| distance(g, at) < 4.0 || distance(g, here) > 60.0) {
            // D'un point de vol à l'autre, à bonne distance de sa cible.
            // Et d'où il le voit, si possible.
            let mut fair: Vec<Vec2> = spots().filter(|p| (12.0..45.0).contains(&distance(*p, here)) && distance(*p, at) > 5.0 && clear(&self.level.solids, at, *p)).collect();
            if fair.iter().any(|p| clear(&self.level.solids, *p, here)) {
                fair.retain(|p| clear(&self.level.solids, *p, here));
            }
            self.sun.goal = if fair.is_empty() {
                spots().filter(|p| clear(&self.level.solids, at, *p) && distance(*p, at) > 4.0).min_by(|a, b| distance(*a, here).total_cmp(&distance(*b, here)))
            } else {
                Some(fair[self.dice.below(fair.len())])
            };
        }
        crowd.soar(APOLLO, Some((self.sun.goal.unwrap_or(at), if hurt < 5.0 { FLY * 2.0 } else { FLY * 0.5 })));
    }
}
