//! Scénario d'Arès (Ares.cs) : la chute dans l'arène, les épreuves de ses enfants, Diomède et le dieu lui-même.
use super::{Keep, Scene};
use xnb2png::crowd::Crowd;
use xnb2png::game::Play;
use xnb2png::level::GLADIATOR;
use xnb2png::loot::Spill;
use xnb2png::noise;
use xnb2png::physics::{Vec2, STEP};
use xnb2png::waypoints::distance;

const ARES: &str = "ares\\ares-arena";
const DIOMEDES: &str = "ares\\diomedes";
const LANCE: &str = "WeaponsEnemies/Diomedes-doru-drop";
/// Cavaliers, et allure de leurs chevaux (Maxspeed_Running).
const RIDERS: [&str; 2] = ["ares\\phobos", "ares\\deimos"];
const GALLOP: f32 = 45.0;
/// Où s'arrête le sol d'Éris, et temps pendant lequel un corps compte encore (BodyRemoveTime).
const SUMMIT: f32 = -321.0;
const CORPSE: f32 = 5.0;

#[derive(Default)]
pub struct War {
    /// Depuis quand Arès a chargé le joueur.
    kick: Option<f32>,
    still: bool,
    opened: bool,
    /// Diomède est vulnérable jusqu'à cet instant.
    bare: f32,
    /// Le sol d'Éris s'est mis en marche.
    risen: bool,
    /// Vers où galope chaque cavalier.
    lanes: [Option<f32>; 2],
}

impl Scene {
    pub(super) fn stage_ares(&mut self, name: &str, play: &mut Play, crowd: Option<&mut Crowd>, keep: &mut Keep) {
        let Some(crowd) = crowd else { return };
        let knows = |scene: &Scene, keep: &Keep, word: &str| scene.story.holds(&keep.saga, None, word);
        match name {
            "ares" => {
                if self.since <= STEP * 1.5 {
                    self.story.drop_level("trap01 trap02 drop01 drop02 drop03 drop04");
                }
                if knows(self, keep, "KICKTIME") {
                    self.hurl(play, crowd, knows(self, keep, "obj-ares"));
                }
                if knows(self, keep, "ErisDead PhobosDeimosDead OtusEphialtesDead") && !std::mem::replace(&mut self.war.opened, true) {
                    self.level.unseal("DemDoor");
                }
                if knows(self, keep, "DiomedesDead") && !std::mem::replace(&mut self.war.still, true) {
                    self.level.disarm();
                }
                if !knows(self, keep, "Ares-Dead") {
                    let music = if knows(self, keep, "ITS_ON") { "Ares" } else { "Silence" };
                    self.tune = Some((music.to_string(), false));
                }
                // Seule la lance de Diomède entame sa protection ; elle s'y brise.
                let Some(who) = crowd.whose(ARES) else { return };
                let open = self.story.holds(&keep.saga, Some(who), "AresHit");
                crowd.ward(ARES, !open);
                if !open && crowd.pricked(ARES) {
                    self.story.brief(who, "AresHit");
                    self.heeded = self.story.turn.wrapping_sub(1);
                    keep.bag.remove(LANCE, 1);
                    self.redress = true;
                }
            }
            "ares-diomedes" => {
                let Some((at, health, _)) = crowd.vitals(DIOMEDES) else { return };
                if knows(self, keep, "DiomedesDie") {
                    return crowd.slay_all(DIOMEDES);
                }
                if self.shots.burst("diomedes-water", at, 4.5) {
                    self.war.bare = self.since + 10.0;
                }
                crowd.ward(DIOMEDES, self.war.bare <= self.since && health > 10.0);
            }
            "ares-eris" if knows(self, keep, "StartFloor") && !knows(self, keep, "RisingFloorDone") => self.lift_floor(play, crowd, keep),
            "ares-phobosdeimos" => self.joust(play, crowd),
            _ => {}
        }
    }

    /// D'un coup de pied, Arès envoie le joueur au fond de la fosse. `down` : il y est.
    fn hurl(&mut self, play: &mut Play, crowd: &mut Crowd, down: bool) {
        if down {
            if self.war.kick.take().is_some() {
                self.frozen = false;
                play.strike_pose("prone-back-recover");
            }
            // Il se relève avant de pouvoir être blessé.
            play.fighter.warded &= !play.grounded();
            return crowd.remove("main-ares");
        }
        if self.talking.is_some() || !play.fighter.alive() {
            return;
        }
        let time = self.war.kick.unwrap_or(0.0);
        if time == 0.0 {
            if let Some(who) = crowd.called("main-ares") {
                crowd.strike_pose(who, "special-lunge");
            }
        }
        self.war.kick = Some(time + STEP);
        (self.frozen, play.fighter.warded) = (true, true);
        if time < 0.5 {
            return;
        }
        if time < 0.5 + STEP * 1.5 {
            play.body.velocity = (40.0, -28.0);
        } else if play.body.velocity.0 < 14.0 {
            play.body.velocity.0 += 1.5;
        }
        play.strike_pose("prone-back-inair");
    }

    /// Le sol monte tant que gît un gladiateur tué par le joueur ; sinon il redescend, moins vite.
    fn lift_floor(&mut self, play: &mut Play, crowd: &mut Crowd, keep: &mut Keep) {
        let here = play.body.position;
        let Some(height) = self.level.rig_mut("Floor").map(|r| r.at.1) else { return };
        let start = self.level.place("Floor").map_or(height, |p| p.1);
        if !std::mem::replace(&mut self.war.risen, true) {
            self.level.seal("MainDoor");
            // spawn_ares_risingfloor : de quoi se battre.
            let spots: Vec<Vec2> = self.level.spawners.iter().map(|s| s.at).collect();
            for (i, at) in spots.into_iter().enumerate().filter(|(i, _)| i % 3 == 0) {
                let what = if i % 2 == 0 { "Carry/boulder" } else { "Carry/block" };
                self.loot.spill(&Spill { at, always: vec![what.to_string()], ..Spill::default() }, &keep.bag);
            }
        }
        let (count, prize) = crowd.roll_call("gladitor", CORPSE);
        if count < 4 {
            let points = &self.level.paths.points;
            if !points.is_empty() {
                let at = points[self.dice.below(points.len())].at;
                if at.1 < here.1 && distance(at, here) > 20.0 && crowd.summon(GLADIATOR, at) {
                    self.heeded = self.story.turn.wrapping_sub(1);
                }
            }
        }
        if let Some(floor) = self.level.rig_mut("Floor") {
            if prize {
                floor.at.1 -= 0.05;
            } else if floor.at.1 < start {
                floor.at.1 += 0.01;
            }
        }
        if height < SUMMIT {
            self.story.add(&mut keep.saga, "RisingFloorDone");
            self.tune = None;
            noise::flat("FX_RisingFloor_End");
            self.level.unseal("FinalDoor");
            self.level.disarm();
            crowd.slay_all("gladitor");
        }
    }

    /// Phobos et Deimos chargent d'un bout à l'autre de l'arène, tant qu'ils sont en selle.
    fn joust(&mut self, play: &Play, crowd: &mut Crowd) {
        if self.since <= STEP * 1.5 {
            RIDERS.iter().for_each(|r| crowd.ride(r, "horse"));
        }
        let here = play.body.position;
        let ends = self.level.paths.points.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.at.0), b.max(p.at.0)));
        for (i, rider) in RIDERS.into_iter().enumerate() {
            let Some((at, ..)) = crowd.vitals(rider).filter(|v| v.1 > 0.0) else { continue };
            let lane = self.war.lanes[i];
            // Arrivé au bout de sa course, il fait demi-tour et vise l'autre côté du joueur.
            if lane.is_none_or(|x| (x - at.0).abs() < 7.0) {
                let way = if at.0 < here.0 { 1.0 } else { -1.0 };
                self.war.lanes[i] = Some((here.0 + way * (30.0 + 12.0 * i as f32)).clamp(ends.0 + 4.0, ends.1 - 4.0));
            }
            let pace = if crowd.fights(rider) { GALLOP } else { 0.0 };
            if let Some(x) = self.war.lanes[i].filter(|_| pace > 0.0 && !crowd.truce) {
                crowd.spur(rider, (x, at.1), pace);
            }
        }
    }
}
