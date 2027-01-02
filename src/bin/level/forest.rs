//! Scénarios de la forêt : la bagarre des satyres (Forest.cs) et la chasse d'Artémis (ForestGrove.cs).
use super::{Keep, Scene};
use xnb2png::crowd::Crowd;
use xnb2png::game::Play;
use xnb2png::level::{DRYAD, HIND, STAG};
use xnb2png::noise;
use xnb2png::physics::{Vec2, STEP};
use xnb2png::waypoints::{clear, distance};

const ARTEMIS: &str = "forest\\artemis";
const WOLF: &str = "forest\\wolf";
/// Fontaines à toucher pour que le miroir se retourne, et distance qui suffit.
const MIRRORS: u32 = 4;
const TOUCH: f32 = 10.0;

/// Où en est la chasse.
#[derive(Default)]
pub struct Hunt {
    /// Le joueur se métamorphose : depuis quand.
    change: Option<f32>,
    /// Fontaines touchées, et celles qui brillent encore.
    hits: u32,
    lit: Option<Vec<(i32, Vec2)>>,
    /// Satyres : depuis quand ils se battent.
    brawl: f32,
    /// La biche a pris de l'avance : elle trotte, sauf si on vient de la blesser.
    ahead: bool,
    health: f32,
    hurt: f32,
    /// Artémis n'a plus vu sa proie depuis ce temps.
    blind: f32,
}

impl Hunt {
    /// La métamorphose ne se retient pas d'une partie à l'autre.
    pub fn busy(&self) -> bool {
        self.change.is_some() || self.hits > 0
    }
}

impl Scene {
    pub(super) fn stage_forest<'a>(&mut self, name: &str, play: &mut Play<'a>, crowd: Option<&mut Crowd<'a>>, keep: &mut Keep) {
        let Some(crowd) = crowd else { return };
        match name {
            "forest-temple" => {
                // Les derniers satyres tombent d'eux-mêmes.
                if self.story.holds(&keep.saga, None, "satyr-fight2") {
                    self.hunt.brawl += STEP;
                }
                let left = crowd.count("satyr");
                if left > 0 && (left <= 2 || self.hunt.brawl > 8.0) {
                    crowd.slay_all("satyr");
                }
            }
            "forest-grove" => self.stage_grove(play, crowd, keep),
            _ => {}
        }
    }

    fn stage_grove<'a>(&mut self, play: &mut Play<'a>, crowd: &mut Crowd<'a>, keep: &mut Keep) {
        if self.hunt.lit.is_none() {
            self.relight();
        }
        let here = play.body.position;
        if let Some((at, health, most)) = crowd.vitals(HIND) {
            return self.stage_hind(here, (at, health, most), crowd, keep);
        }
        let Some((at, health, _)) = crowd.vitals(ARTEMIS) else { return };
        if health <= 0.0 {
            // Vaincue : les fontaines s'éteignent et le joueur reprend sa forme.
            for (id, _) in self.hunt.lit.replace(vec![]).unwrap_or_default() {
                self.level.kindle(id, false);
            }
            if play.transformed() {
                self.reshape(play, crowd, keep);
            }
            self.hunt.hits = 0;
            return;
        }
        if play.transformed() {
            if self.mirror(here) {
                // Le miroir se retourne : à elle de fuir.
                self.reshape(play, crowd, keep);
                if let Some(at) = crowd.morph(ARTEMIS, HIND) {
                    self.particles.trigger("dust-spawn", at, None);
                    noise::cue("spawn", at);
                }
                (self.hunt.ahead, self.hunt.health, self.hunt.hurt) = (false, health, f32::MIN);
                self.relight();
                self.heeded = self.story.turn.wrapping_sub(1);
                return;
            }
        } else if crowd.fights(ARTEMIS) && self.talking.is_none() && play.fighter.alive() {
            let time = *self.hunt.change.get_or_insert(0.0);
            if time == 0.0 {
                play.strike_pose("divine_rise");
            }
            self.hunt.change = Some(time + STEP);
            if time > play.length("divine_rise") {
                self.hunt.change = None;
                if let Some(stag) = crowd.role(STAG) {
                    self.particles.trigger("dust-spawn", here, None);
                    noise::cue("spawn", here);
                    play.transform(stag);
                    self.tune = Some(("Artemis".to_string(), false));
                    self.story.add(&mut keep.saga, "StartWolveSpawn");
                    for at in crowd.swap(DRYAD, None) {
                        self.particles.trigger("dust-spawn", at, None);
                        noise::cue("spawn", at);
                    }
                }
            }
        }
        // Semée, ou sans rien voir, elle reparaît plus près : ni trop, ni trop loin.
        let sees = clear(&self.level.solids, at, here);
        self.hunt.blind = if sees || !crowd.fights(ARTEMIS) { 0.0 } else { self.hunt.blind + STEP };
        if crowd.fights(ARTEMIS) && (distance(at, here) > 50.0 || self.hunt.blind > 4.0) {
            let lean = |p: Vec2| (p.0 - here.0).hypot((p.1 - here.1) * 2.0);
            let spots = || self.level.paths.points.iter().map(|p| p.at).filter(|p| distance(*p, here) >= 35.0 && lean(*p) < 50.0);
            let best = |seen: bool| spots().filter(|p| !seen || clear(&self.level.solids, *p, here)).min_by(|a, b| lean(*a).total_cmp(&lean(*b)));
            if let Some(spot) = best(true).or_else(|| best(false)) {
                self.hunt.blind = 0.0;
                crowd.relocate(ARTEMIS, spot);
                self.particles.trigger("flora-explosion", spot, None);
            }
        }
    }

    /// Artémis en biche court d'une fontaine à l'autre ; à la quatrième, elle redevient elle-même.
    fn stage_hind(&mut self, here: Vec2, (at, health, most): (Vec2, f32, f32), crowd: &mut Crowd, keep: &mut Keep) {
        if health <= 0.0 {
            crowd.morph(HIND, ARTEMIS);
            self.heeded = self.story.turn.wrapping_sub(1);
            crowd.slay_all(ARTEMIS);
            return;
        }
        if health < std::mem::replace(&mut self.hunt.health, health) {
            self.hunt.hurt = self.since;
        }
        self.hunt.ahead |= distance(at, here) > 20.0;
        let pace = if self.hunt.ahead { 20.0 } else { 70.0 } * if self.since - self.hunt.hurt < 5.0 { 1.5 } else { 1.0 };
        let runs = self.story.holds(&keep.saga, None, "StartRunning") && self.talking.is_none();
        let next = self.hunt.lit.iter().flatten().map(|f| f.1).min_by(|a, b| distance(*a, at).total_cmp(&distance(*b, at)));
        crowd.lure(HIND, next.filter(|_| runs), pace);
        if runs && self.mirror(at) {
            self.particles.trigger("dust-spawn", at, None);
            noise::cue("spawn", at);
            crowd.morph(HIND, ARTEMIS);
            let fit = health / most;
            crowd.arm(ARTEMIS, if fit < 0.45 { Some(1) } else if fit < 0.75 { Some(0) } else { None });
            self.relight();
            self.heeded = self.story.turn.wrapping_sub(1);
        }
    }

    /// Qui passe là éteint la fontaine la plus proche ; vrai à la quatrième.
    fn mirror(&mut self, at: Vec2) -> bool {
        let Some(list) = &mut self.hunt.lit else { return false };
        let Some(i) = list.iter().position(|f| distance(f.1, at) < TOUCH) else { return false };
        let (id, spot) = list.remove(i);
        self.particles.trigger("moon-burst", spot, None);
        self.level.kindle(id, false);
        self.hunt.hits += 1;
        let turned = self.hunt.hits == MIRRORS;
        if turned {
            self.hunt.hits = 0;
        }
        turned
    }

    fn relight(&mut self) {
        self.hunt.lit = Some(self.level.fountains.clone());
        for (id, _) in self.level.fountains.clone() {
            self.level.kindle(id, true);
        }
    }

    /// DeerToHuman : il reprend sa forme, et les loups la leur.
    fn reshape(&mut self, play: &mut Play, crowd: &mut Crowd, _keep: &mut Keep) {
        self.particles.trigger("dust-spawn", play.body.position, None);
        noise::cue("spawn", play.body.position);
        play.revert();
        self.story.drop_level("StartWolveSpawn");
        for at in crowd.swap(WOLF, Some(DRYAD)) {
            self.particles.trigger("dust-spawn", at, None);
            noise::cue("spawn", at);
        }
    }
}
