//! Scénario de la mer (Sea.cs) : le navire et sa boussole, Thétis, Hipparque, la colonne des séismes, la marée
//! du temple et Poséidon.
use super::{Keep, Reply, Scene};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use xnb2png::character::find;
use xnb2png::crowd::Crowd;
use xnb2png::game::Play;
use xnb2png::hud::Quad;
use xnb2png::noise;
use xnb2png::physics::{Vec2, STEP};
use xnb2png::story::Saga;
use xnb2png::scene::{Mode, Vertex};
use xnb2png::water;
use xnb2png::xnb::{self, Texture};

const POSEIDON: &str = "sea\\poseidon";
const HORSELORD: &str = "sea\\horselord";

/// SeaMaps (ScreenManager.cs) : du nord au sud, d'ouest en est.
const GRID: [[&str; 5]; 5] = [
    ["Sea-A1-ship", "Sea-HorseIsland", "Sea-A3", "Sea-A4", "Sea-A5-island"],
    ["Sea-B1", "Sea-B2-island", "Sea-B3", "Sea-B4-ship", "Sea-B5"],
    ["Sea-C1", "Sea-C2", "Sea-hub", "Sea-C4", "Sea-Quake"],
    ["Sea-Temple", "Sea-D2", "Sea-D3-ship", "Sea-D4", "Sea-D5-island"],
    ["Sea-E1-sunkenship", "Sea-E2-island", "Sea-E3", "Sea-E4", "Sea-E5"],
];

/// GameScreenFadeLong : 0,005 par pas, pendant que le navire prend le large.
const CROSSING: f32 = 200.0 * STEP;
const SAIL: f32 = 500_000.0;
/// Ce qui ramène le navire au milieu de l'arène, et au-delà de quelles parts de sa largeur on insiste.
const ARENA: f32 = 800.0;
const DRIFT: f32 = 200_000.0;
/// La mer monte de 2,6 pixels par pas.
const FLOOD: f32 = 2.6 / 24.0;

/// La carte ouverte devant la boussole.
pub struct Chart {
    /// Niveau voisin et direction (player_compass).
    pub choices: Vec<(String, String)>,
    pub chosen: usize,
}

#[derive(Default)]
pub struct Tide {
    pub chart: Option<Chart>,
    /// Où l'on va, et depuis quand on a quitté le mouillage.
    bound: Option<(String, f32)>,
    /// Cartes des coins de mer, par nom de niveau en minuscules ; « sea-base » est le fond.
    images: HashMap<String, usize>,
    /// Depuis quand la colonne des séismes est tombée.
    quake: Option<f32>,
    /// Quand Thétis deviendra poisson.
    molt: Option<f32>,
}

/// Niveaux que l'on atteint d'ici, avec leur direction.
fn bearings(name: &str) -> Vec<(String, String)> {
    let here = if name.eq_ignore_ascii_case("sea-quake-broken") { "sea-quake" } else { name };
    let Some((y, x)) = (0..25).map(|i| (i / 5, i % 5)).find(|&(y, x)| GRID[y][x].eq_ignore_ascii_case(here)) else { return vec![] };
    let at = |dx: i32, dy: i32| GRID.get(usize::try_from(y as i32 + dy).ok()?)?.get(usize::try_from(x as i32 + dx).ok()?).copied();
    let all = [("North", at(0, -1)), ("South", at(0, 1)), ("East", at(1, 0)), ("West", at(-1, 0))];
    all.into_iter().filter_map(|(way, to)| Some((to?.to_string(), way.to_string()))).collect()
}

/// Cartes des lieux déjà visités, celui-ci compris.
pub fn charts(content: &Path, name: &str, keep: &Keep, textures: &mut Vec<Texture>) -> Tide {
    let mut images = HashMap::new();
    let known = |map: &&str| map.eq_ignore_ascii_case(name) || keep.levels.contains_key(&map.to_lowercase());
    for map in ["Sea-base"].into_iter().chain(GRID.iter().flatten().copied().chain(["Sea-Quake-Broken"]).filter(known)) {
        let image = find(content, &format!("SeaMaps/{map}.xnb")).and_then(|p| fs::read(p).ok()).and_then(|d| xnb::read_texture(&d).ok());
        if let Some(image) = image {
            images.insert(map.to_lowercase(), textures.len());
            textures.push(image);
        }
    }
    Tide { images, ..Tide::default() }
}

impl Scene {
    /// Arrivée par la mer : sur le pont, près de la boussole.
    pub(super) fn aboard(&mut self) {
        let Some((_, at)) = self.level.ship() else { return };
        let half = self.hero.as_ref().map_or(3.6, |h| h.spawn.size.1 / 2.0);
        self.put_player(Some((at.0, at.1 - 2.9 - half)));
    }

    /// CompassInteract.
    pub(super) fn consult(&mut self, saga: &Saga) {
        let knows = |word: &str| self.story.holds(saga, None, word);
        if knows("PoseidonNext") && !knows("PoseidonDead") {
            self.tide.bound = Some(("Sea-posideon".to_string(), 0.0));
        } else if self.name.eq_ignore_ascii_case("sea-posideon") {
            self.tide.bound = Some(("Sea-hub".to_string(), 0.0));
        } else {
            let mut choices = bearings(&self.name);
            if knows("Sea-Earthquake") {
                choices.iter_mut().filter(|c| c.0 == "Sea-Quake").for_each(|c| c.0 = "Sea-Quake-Broken".to_string());
            }
            self.tide.chart = (!choices.is_empty()).then_some(Chart { choices, chosen: 0 });
        }
    }

    /// Un geste devant la carte.
    pub(super) fn plot(&mut self, reply: Reply) {
        let Some(chart) = &mut self.tide.chart else { return };
        let n = chart.choices.len();
        match reply {
            Reply::Step(by) => chart.chosen = (chart.chosen as i32 + by).rem_euclid(n as i32) as usize,
            Reply::Skip => self.tide.chart = None,
            Reply::Pick(row) if row >= n => {}
            Reply::Next | Reply::Pick(_) => {
                let row = if let Reply::Pick(row) = reply { row } else { chart.chosen };
                self.tide.bound = Some((chart.choices[row].0.clone(), 0.0));
                self.tide.chart = None;
            }
        }
    }

    /// La carte des mers, lieux connus estompés, lieu présent en clair, objectifs fléchés.
    pub(super) fn sea_map(&self, saga: &Saga, screen: (f32, f32)) -> Vec<Quad> {
        if self.tide.chart.is_none() {
            return vec![];
        }
        let scale = screen.1 / 1080.0;
        let side = 440.0 * scale;
        let (left, top) = ((screen.0 - side) / 2.0, (screen.1 - side) / 2.0 - 190.0 * scale);
        let quad = |image: usize, x: f32, y: f32, w: f32, h: f32, tint: f32, flip: bool| {
            let corner = |u: f32, v: f32| {
                let (px, py) = (x + u * w, y + v * h);
                Vertex { position: [px / screen.0 * 2.0 - 1.0, 1.0 - py / screen.1 * 2.0], uv: [u, if flip { 1.0 - v } else { v }], color: [tint; 4], mode: Mode::Plain as u32 }
            };
            let q = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
            (image, [q[0], q[1], q[2], q[2], q[1], q[3]])
        };
        let here = self.name.to_lowercase();
        let all = self.tide.images.iter().map(|(name, image)| {
            let (rank, tint) = if name == "sea-base" { (0, 1.0) } else if *name == here { (2, 1.0) } else { (1, 0.25) };
            (rank, *image, tint)
        });
        let mut all: Vec<_> = all.collect();
        all.sort_by_key(|a| (a.0, a.1));
        let mut out: Vec<Quad> = all.into_iter().map(|(_, image, tint)| quad(image, left, top, side, side, tint, false)).collect();
        if let Some(hud) = &self.hud {
            let marks: Vec<Vec2> = self.story.marks(saga).into_iter().map(|(x, y)| (left + x * scale, top + y * scale)).collect();
            out.extend(hud.pointers(&marks, scale, screen));
        }
        out
    }

    pub(super) fn stage_sea(&mut self, name: &str, play: &mut Play, crowd: Option<&mut Crowd>, keep: &mut Keep) {
        let Some(crowd) = crowd else { return };
        let knows = |scene: &Scene, keep: &Keep, word: &str| scene.story.holds(&keep.saga, None, word);
        let wind = self.voyage_out();
        if let Some((boat, _)) = self.level.ship() {
            boat.pull = wind * boat.side;
        }
        match name {
            "sea-hub" if knows(self, keep, "SeaObjectives") => self.molt(crowd),
            "sea-temple" => {
                let high = (1..=5).rev().find(|n| knows(self, keep, &format!("L{n}"))).and_then(|n| self.level.place(&format!("Lev{n}")));
                if let (Some(goal), Some(sea)) = (high, self.level.rig_mut("SeaMover")) {
                    if sea.at.1 > goal.1 {
                        sea.at.1 -= FLOOD;
                    }
                }
            }
            "sea-quake" if knows(self, keep, "earthquake") => self.quake(play, crowd, keep),
            "sea-quake-broken" if self.last.eq_ignore_ascii_case("sea-quake") && self.since < 1.0 && !play.grounded() => {
                play.strike_pose("prone-back-inair");
            }
            "sea-horseisland" => self.race(play, crowd, keep),
            "sea-posideon" => self.storm(play, crowd, keep),
            _ => {}
        }
    }

    /// Le navire s'éloigne et l'écran s'assombrit ; puis on est ailleurs. Rend la force du vent.
    fn voyage_out(&mut self) -> f32 {
        let Some((to, time)) = &mut self.tide.bound else { return 0.0 };
        *time += STEP;
        (self.frozen, self.shade) = (true, (*time / CROSSING).min(1.0));
        if *time >= CROSSING && self.exit.is_none() {
            let to = to.clone();
            self.leave(&to, "compass");
        }
        SAIL
    }

    /// Thétis s'élève, puis s'en va sous la forme d'un poisson.
    fn molt(&mut self, crowd: &mut Crowd) {
        let Some(who) = crowd.whose("sea\\thetis_sea").filter(|_| self.talking.is_none()) else { return };
        match self.tide.molt {
            None => {
                crowd.strike_pose(who, "divine_rise");
                self.tide.molt = Some(self.since + crowd.length(who, "divine_rise"));
            }
            Some(at) if at <= self.since => {
                if let Some(at) = crowd.morph("sea\\thetis_sea", "sea\\thetis_fish") {
                    self.particles.trigger("dust-spawn", at, None);
                    noise::cue("spawn", at);
                }
                self.heeded = self.story.turn.wrapping_sub(1);
            }
            _ => {}
        }
    }

    /// La pierre brisée, le temple s'effondre et le sol se dérobe.
    fn quake(&mut self, play: &Play, crowd: &mut Crowd, keep: &mut Keep) {
        let old = self.tide.quake.unwrap_or(0.0);
        let time = old + STEP;
        self.tide.quake = Some(time);
        self.tune = Some(("Silence".to_string(), false));
        if old == 0.0 {
            noise::flat("FX_EarthQuake");
        }
        let here = play.body.position;
        if old == 0.0 {
            self.story.add_world(&mut keep.saga, "Sea-Earthquake");
            crowd.slay_near(here, (42.0, 25.0));
            if let Some(tower) = self.level.rig_mut("mov1") {
                tower.on = true;
            }
        }
        for (when, tags) in [(0.2, &["eq1", "eq2", "eq3", "eq4"][..]), (1.0, &["eq5", "eq6"][..])] {
            if (old..time).contains(&when) {
                for at in tags.iter().flat_map(|t| self.level.shed(t)) {
                    self.particles.trigger("impact-stomp", at, None);
                }
            }
        }
        if time > 1.0 {
            (self.frozen, self.shade) = (true, ((time - 1.0) / 2.0).min(1.0));
            if self.shade >= 1.0 && self.exit.is_none() {
                self.leave("Sea-Quake-Broken", "Start");
            }
        }
    }

    /// Le sol tremble : de combien décaler la caméra, en pixels.
    pub(super) fn tremor(&self) -> (f32, f32) {
        let Some(time) = self.tide.quake else { return (0.0, 0.0) };
        (9.0 * (time * 71.0).sin(), 14.0 * (time * 53.0).cos())
    }

    /// Hipparque mène sa course d'un bout à l'autre de l'île, et ses cavaliers chargent le joueur.
    fn race(&mut self, play: &Play, crowd: &mut Crowd, keep: &mut Keep) {
        if self.since <= STEP * 1.5 {
            crowd.ride(HORSELORD, "horse_ridable_lord");
        }
        crowd.saddle_up("sea\\horselord_rider", "horse_ridable");
        if !self.story.holds(&keep.saga, None, "StartRace") {
            return;
        }
        crowd.joust("sea\\horselord_rider", play.body.position, 36.0);
        let Some((at, health, most)) = crowd.vitals(HORSELORD).filter(|v| v.1 > 0.0) else { return };
        // StateBehavoirs de sa fiche : à chaque perte de santé, il galope vers un autre bout.
        let legs = [("left", "HIT_LEFT", 0.33), ("top", "HIT_TOP", 0.66), ("right", "HIT_RIGHT", 0.9)];
        let leg = legs.iter().find(|(_, word, part)| health < most * part && !self.story.holds(&keep.saga, None, word));
        let Some((tag, word, _)) = leg else {
            // Il caracole autour du joueur.
            crowd.joust(HORSELORD, play.body.position, 40.0);
            return;
        };
        let Some(goal) = self.level.place(tag) else { return };
        if (at.0 - goal.0).abs() < 10.0 {
            self.story.add(&mut keep.saga, word);
        } else {
            crowd.spur(HORSELORD, goal, if crowd.since_hit(HORSELORD) < 5.0 { 60.0 } else { 40.0 });
        }
    }

    /// Le combat contre Poséidon : la pluie, la houle, ses renforts et sa fin.
    fn storm(&mut self, play: &mut Play, crowd: &mut Crowd, keep: &mut Keep) {
        let foe = crowd.vitals(POSEIDON);
        let over = self.story.holds(&keep.saga, None, "PoseidonDead") || foe.is_none_or(|f| f.1 <= 0.0);
        let fight = self.story.holds(&keep.saga, None, "PosiedonFightStart");
        for rain in ["rain1", "rain2"] {
            self.level.paint(rain, fight && !over, self.since < 0.1);
        }
        if let Some((boat, at)) = self.level.ship().filter(|_| self.tide.bound.is_none()) {
            boat.pull = if at.0 < ARENA / 2.0 { DRIFT } else { -DRIFT };
            if at.0 > ARENA * 0.85 {
                boat.pull -= 2.0 * DRIFT;
            } else if at.0 < ARENA * 0.15 {
                boat.pull += 2.0 * DRIFT;
            }
        }
        if over {
            crowd.slay_near(play.body.position, (ARENA, ARENA));
            if let Some(sea) = self.level.rig_mut("SeaMover") {
                sea.on = false;
                if sea.at.1 < -50.0 {
                    sea.at.1 += 0.1;
                }
            }
            return;
        }
        // CFunc.Hit : qui le frappe depuis l'eau ne l'entame pas.
        let wet = water::depth(&self.level.pools, play.body.position, play.size().1).is_some_and(|d| d.0 > 0.0);
        crowd.ward(POSEIDON, wet);
        let Some((at, health, most)) = foe else { return };
        if health < most * 0.5 && !self.story.holds(&keep.saga, None, "SeaCreatures") {
            self.story.add(&mut keep.saga, "SeaCreatures");
        }
        if crowd.pace(POSEIDON) > 10.0 {
            self.particles.trigger("swim-bubbles", (at.0, at.1 + 12.0), Some(self.since));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_depuis_la_carte() {
        let names = |at: &str| bearings(at).into_iter().map(|(to, way)| format!("{way} {to}")).collect::<Vec<_>>();
        assert_eq!(names("sea-hub"), ["North Sea-B3", "South Sea-D3-ship", "East Sea-C4", "West Sea-C2"]);
        // Au bord de la carte, on ne va pas plus loin.
        assert_eq!(names("Sea-A1-ship"), ["South Sea-B1", "East Sea-HorseIsland"]);
        assert_eq!(names("Sea-Quake-Broken"), names("Sea-Quake"));
        assert!(names("Sea-posideon").is_empty());
    }
}
