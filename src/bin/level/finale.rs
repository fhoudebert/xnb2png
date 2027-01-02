//! Le dernier combat et l'épilogue (VillageZeus.cs, VillageEnd.cs) : Zeus géant, le joueur qui le devient, et l'homme d'argile.
use super::{Keep, Scene};
use xnb2png::crowd::Crowd;
use xnb2png::game::Play;
use xnb2png::level::{NEWBORN, NIKANDREOS, UNIT};
use xnb2png::noise;
use xnb2png::physics::{Vec2, STEP};
use xnb2png::waypoints::distance;

const ZEUS: &str = "village-end\\zeus-giant";
/// World.SlowMo d'un événement, et de la chute de Zeus.
const SLOW: f32 = 0.15;
const FALL: f32 = 0.4;
/// AnimationScale du géant à ses débuts : 0,3 sur 3.
const SPROUT: f32 = 0.1;
/// TriggerPress\clayhuman.
const CLAY: &str = "43425119";
/// Portée de la main d'un géant (EndGiant).
const ARM: f32 = 25.0;

#[derive(Default)]
pub struct Finale {
    /// RealTime depuis que Zeus a fini de parler.
    awe: Option<f32>,
    /// SlowmoEventTime.
    slow_until: f32,
    /// Depuis quand Zeus est tombé.
    won: Option<f32>,
    /// Depuis quand il façonne l'argile, et s'il l'a brisée, modelée, animée.
    create: Option<f32>,
    shattered: bool,
    shaped: bool,
    shown: bool,
    alive: bool,
    risen: bool,
    over: bool,
}

impl Finale {
    /// Plus d'interface une fois l'argile entre ses mains.
    pub(super) fn epilogue(&self) -> bool {
        self.create.is_some()
    }
}

impl Scene {
    pub(super) fn stage_finale<'a>(&mut self, name: &str, play: &mut Play<'a>, crowd: Option<&mut Crowd<'a>>, keep: &mut Keep) {
        let Some(crowd) = crowd else { return };
        let real = STEP / self.slow;
        self.slow = 1.0;
        if name == "village-end" {
            return self.epilogue(play, crowd, keep);
        }
        if name != "village-zeus" {
            return;
        }
        let knows = |word: &str| self.story.holds(&keep.saga, None, word);
        let [done, struck, started, mut giant, fight] = ["village-zeus-done", "GiantHitHuman", "StartTransform", "PlayerGiant", "GiantFight"].map(knows);
        if self.since > 3.0 && self.since - STEP <= 3.0 {
            self.level.light("EndFire", false);
        }
        if (giant || started) && !play.titanic() {
            // Une partie reprise en plein duel : la position gardée est celle du géant.
            play.body.position.1 += crowd.role(NIKANDREOS).map_or(0.0, |npc| (npc.spawn.size.1 - play.size().1) / 2.0);
            crowd.role(NIKANDREOS).into_iter().for_each(|npc| play.swell(npc, true, 1.0));
        }
        if struck && !giant && play.fighter.alive() {
            giant = self.awaken(play, crowd, keep, started, real);
        }
        self.level.pane("inviswall1", !giant);
        self.level.pane("inviswall2", giant);
        let Some((at, health, _)) = crowd.vitals(ZEUS) else { return };
        let here = play.body.position;
        play.focus = Some(at).filter(|_| health > 0.0);
        if health <= 0.0 {
            // GodDeath : tout ralentit, la caméra suit sa tête, puis le village s'efface.
            let time = self.finale.won.map_or(0.0, |t| t + STEP);
            self.finale.won = Some(time);
            (self.slow, self.frozen) = (FALL, true);
            self.glide(crowd.head(ZEUS).unwrap_or(at));
            let length = crowd.whose(ZEUS).map_or(0.0, |who| crowd.length(who, "die-forward")).max(3.0);
            self.shade = (time - length + 1.0).clamp(0.0, 1.0);
            if time > length && !done {
                self.story.add(&mut keep.saga, "village-zeus-done");
                self.sent = true;
                self.leave("village-end", "");
            }
            return;
        }
        if !giant || !play.titanic() {
            return;
        }
        // Chaque coup reçu suspend le temps.
        if play.fighter.last_hit > play.fighter.time - 0.1 || crowd.hit_since(ZEUS) < 0.1 {
            self.finale.slow_until = self.since + 0.1;
        }
        if self.finale.slow_until > self.since {
            self.slow = SLOW;
        }
        // CollideWithEnemy : deux géants ne se traversent pas.
        let gap = play.size().0 - (here.0 - at.0).abs();
        if gap > 0.0 && (here.1 - at.1).abs() < play.size().1 {
            let side = if here.0 < at.0 { -1.0 } else { 1.0 };
            play.body.position.0 += side * gap * 0.25;
            crowd.nudge(ZEUS, -side * gap * 0.25);
        }
        if fight && self.talking.is_none() && play.fighter.alive() {
            let (dx, dy) = ((here.0 - at.0) / 2.0, (here.1 - at.1) / 2.0);
            let far = dx.hypot(dy).max(0.1);
            let most = far.min(20.0) / far;
            self.glide((here.0 - dx * most, here.1 - dy * most));
            self.zoom += (0.9 - self.zoom) * 0.03;
        }
    }

    /// Frappé par la foudre, le joueur grandit. Vrai une fois debout.
    fn awaken<'a>(&mut self, play: &mut Play<'a>, crowd: &mut Crowd<'a>, keep: &mut Keep, started: bool, real: f32) -> bool {
        let time = self.finale.awe.map_or(0.0, |t| t + real);
        self.finale.awe = Some(time);
        self.frozen = true;
        if time < 1.0 {
            return false;
        }
        if time < 15.0 {
            self.slow = SLOW;
        }
        if time < 8.0 {
            if !play.posing() {
                play.strike_pose("divine_rise_end");
                if time < 5.0 {
                    self.particles.trigger("lightning-bolt01", play.body.position, None);
                    noise::cue("BlastElectric", play.body.position);
                    self.level.glow(play.body.position, 60.0, 0.6);
                }
            }
        } else if time < 15.0 {
            if !started && !play.titanic() {
                self.particles.trigger("dust-spawn", play.body.position, None);
                noise::flat("FX_TurnGiant");
                if let Some(npc) = crowd.role(NIKANDREOS) {
                    play.swell(npc, true, SPROUT);
                    play.strike_pose("transform");
                }
                self.story.add(&mut keep.saga, "StartTransform");
            } else {
                // AnimationScale += 0,01 à chaque image, sur 3.
                play.grow(0.01 / 3.0 * real * 60.0);
                if !play.posing() {
                    play.strike_pose("transform");
                }
            }
        } else {
            play.grow(1.0);
            self.frozen = false;
            if play.grounded() {
                self.story.add_world(&mut keep.saga, "PlayerGiant");
                return true;
            }
        }
        false
    }

    /// L'histoire est finie (ExitToCredits).
    pub fn ended(&self) -> bool {
        self.finale.over
    }

    /// VillageEnd.cs : il marche jusqu'à l'argile, en tire un homme, et la foudre lui donne la vie.
    fn epilogue<'a>(&mut self, play: &mut Play<'a>, crowd: &mut Crowd<'a>, keep: &mut Keep) {
        if !play.titanic() {
            crowd.role(NIKANDREOS).into_iter().for_each(|npc| play.swell(npc, false, 1.0));
        }
        let Some(clay) = self.clay() else { return };
        let here = play.body.position;
        let far = distance(clay, here);
        play.focus = Some(clay).filter(|_| far < 50.0);
        if far < 80.0 && !self.finale.risen {
            self.glide(((here.0 + clay.0) / 2.0, (here.1 + clay.1) / 2.0));
        }
        if !self.story.holds(&keep.saga, None, "ClayHumanStarted") {
            return;
        }
        self.frozen = true;
        let length = play.length("create") + 0.1;
        let time = self.finale.create.map_or(0.0, |t| t + STEP);
        if self.finale.create.replace(time).is_none() {
            play.strike_pose("create");
        }
        if time < length {
            // CurrentKeyframe entre 3 et 65, à quinze images par seconde.
            if time > 2.0 && time < 65.0 / 15.0 {
                if !std::mem::replace(&mut self.finale.shattered, true) {
                    self.level.erase(CLAY);
                    noise::cue("FX_FinalScene_BoulderCrush", clay);
                }
                let spot = (clay.0 + (self.dice.roll() - 0.5) * 10.0, clay.1 + 6.0 - self.dice.roll() * 5.0);
                self.particles.trigger("impact-ground", spot, None);
            }
            if time > 4.0 && !std::mem::replace(&mut self.finale.shaped, true) {
                crowd.summon(NEWBORN, (clay.0, clay.1));
                if let Some(who) = crowd.whose(NEWBORN) {
                    crowd.hold_pose(who, "onground_idle", 1e6);
                }
            }
            if self.finale.shaped && !std::mem::replace(&mut self.finale.shown, true) {
                self.story.add(&mut keep.saga, "ShowGuy");
            }
            return;
        }
        let life = time - length - 2.0;
        if !play.posing() {
            play.strike_pose(if (0.0..3.0).contains(&life) { "create-lightning" } else { "create-idle" });
        } else if life >= 0.0 && life < STEP {
            play.strike_pose("create-lightning");
        }
        let guy = crowd.whose(NEWBORN);
        if life > 14.0 / 15.0 && !std::mem::replace(&mut self.finale.alive, true) {
            let at = crowd.vitals(NEWBORN).map_or(clay, |v| v.0);
            self.particles.trigger("lightning-bolt01", at, None);
            noise::cue("BlastElectric", at);
            self.level.glow(at, 60.0, 0.8);
        }
        if life > 3.0 && !std::mem::replace(&mut self.finale.risen, true) {
            if let Some(who) = guy {
                crowd.look(who, here.0 < clay.0);
                crowd.strike_pose(who, "onground_stand");
            }
        }
        if life > 8.0 {
            // La caméra s'élève, et le jeu s'achève.
            let up = (life - 8.0) * (life - 8.0) * 0.6;
            self.gaze = ((self.gaze.0 .0, self.gaze.0 .1 - (up.min(100.0) - ((life - STEP - 8.0).max(0.0).powi(2) * 0.6).min(100.0)) * UNIT), 1.0);
        } else if self.finale.risen {
            self.gaze.1 = 1.0;
        }
        self.shade = ((life - 14.0) / 5.0).clamp(0.0, 1.0);
        if self.finale.over {
            // CreditsMusic.
            self.tune = Some(("Aristesia".to_string(), false));
        } else if life > 14.0 {
            self.tune = Some(("Silence".to_string(), false));
        }
        if life > 19.0 && !std::mem::replace(&mut self.finale.over, true) {
            self.announce("The End".to_string());
        }
    }

    /// Où attend l'argile (trois unités plus haut).
    fn clay(&self) -> Option<Vec2> {
        self.level.place(CLAY).map(|p| (p.0, p.1 - 3.0))
    }

    /// L'argile est-elle à portée du géant ?
    pub(super) fn kneads(&self, play: &Play, keep: &Keep) -> Option<Vec2> {
        let clay = self.clay().filter(|_| self.name.eq_ignore_ascii_case("village-end") && play.titanic())?;
        let near = (play.body.position.0 - clay.0).abs() < ARM && !self.story.holds(&keep.saga, None, "ClayHumanStarted");
        near.then_some(clay)
    }

    /// Le regard glisse vers ce point (unités du monde).
    fn glide(&mut self, to: Vec2) {
        let u = (self.gaze.1 + 3.0 * STEP).min(1.0);
        let old = if self.gaze.1 > 0.0 { self.gaze.0 } else { (to.0 * UNIT, to.1 * UNIT) };
        self.gaze = ((old.0 + (to.0 * UNIT - old.0) * 0.1, old.1 + (to.1 * UNIT - old.1) * 0.1), u);
    }
}
