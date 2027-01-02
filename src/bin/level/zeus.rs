//! Scénario de Zeus (Zeus.cs) : sa voix dans la forteresse, l'orage, la protection que seule la foudre perce, et Héra.
use super::{Keep, Scene};
use std::path::Path;
use xnb2png::crowd::Crowd;
use xnb2png::dialogue::{self, Chat, State};
use xnb2png::game::Play;
use xnb2png::level::{UNIT, WATCHMAN};
use xnb2png::loot::Spill;
use xnb2png::objects;
use xnb2png::noise;
use xnb2png::physics::{Vec2, STEP};
use xnb2png::shots::Explosion;
use xnb2png::waypoints::{clear, distance, Walker};

const ZEUS: &str = "zeus\\zeus";
/// Maxspeed_Fly.
const FLY: f32 = 40.0;
/// Ce qui perce sa protection, avant et après ZeusStage2.
const SPARK: &str = "Weapons/thunderbolt-pickup";
const MIRROR: &str = "Shields/rare-MirrorShield";
/// Ce que les veilleurs peuvent lâcher.
pub const GIFTS: [&str; 3] = [SPARK, MIRROR, "Consumables/PotionHealth"];
/// SlowCamSpeed de chaque passage.
const PANS: [f32; 6] = [15.0, 15.0, 18.0, 21.0, 13.0, 15.0];
/// Temps que la foudre met à tomber une fois annoncée.
const WARNING: f32 = 4.0;

#[derive(Default)]
pub struct Storm {
    /// NextPower : jusque-là, il est sans défense.
    bare: f32,
    /// Il s'est envolé, et vers où.
    aloft: bool,
    goal: Option<Vec2>,
    way: (f32, Vec<Vec2>),
    /// Arme en main, par rang parmi ses réserves.
    armed: usize,
    /// Prochain assaut, et depuis quand dure celui-ci.
    lunge: f32,
    thrust: Option<(f32, bool)>,
    /// Veilleurs vivants au dernier pas.
    watch: Vec<(usize, Vec2)>,
    /// Pour chaque zone d'orage : quand tombe le prochain éclair, et où s'il est annoncé.
    bolts: Vec<(f32, Option<Vec2>)>,
    blasts: Option<[Explosion; 2]>,
    /// Paroles de Zeus déjà entendues, et celles que l'on entend.
    heard: [bool; 6],
    pub voice: Option<Chat>,
    /// La caméra rejoint le joueur depuis ce point, à cette vitesse.
    pan: Option<(Vec2, f32)>,
    at: Vec2,
    saluted: bool,
}

impl Scene {
    pub(super) fn stage_zeus(&mut self, content: &Path, name: &str, play: &mut Play, crowd: Option<&mut Crowd>, keep: &mut Keep) {
        if name == "zeus-hub" {
            self.ages(play, keep);
        }
        let Some(crowd) = crowd else { return };
        if name != "zeus-palace" {
            if !self.frozen {
                self.thunder(content, play, crowd);
            }
            return;
        }
        let knows = |word: &str| self.story.holds(&keep.saga, None, word);
        let [fight, late, dead, speech, done, exit] = ["ZeusFight", "ZeusStage2", "ZeusDead", "HeraSpeech", "HeraSpeechDone", "ExitZeus"].map(knows);
        // Trigger : enchaînée, Héra exulte ; on l'écoute jusqu'au bout.
        self.frozen = speech && !exit;
        if done && !exit && !std::mem::replace(&mut self.storm.saluted, true) {
            play.strike_pose("gesture-weaponfidgit");
        }
        let Some((at, health, _)) = crowd.vitals(ZEUS).filter(|_| fight) else { return };
        if health <= 0.0 || dead {
            crowd.ward(ZEUS, false);
            crowd.soar(ZEUS, None);
            crowd.slay_all("guard-flying");
            return self.level.dry();
        }
        let quiet = self.talking.is_some();
        if !quiet {
            self.thunder(content, play, crowd);
        }
        self.duel(play, crowd, at, late, quiet);
        self.herald(play, crowd, keep, late);
    }

    /// ZeusUpdate et ZeusAI : invulnérable et ailé, sauf dix secondes après que la foudre l'a touché.
    fn duel(&mut self, play: &Play, crowd: &mut Crowd, at: Vec2, late: bool, quiet: bool) {
        let here = play.body.position;
        if crowd.pricked(ZEUS) && self.storm.bare <= self.since {
            (self.storm.bare, self.storm.aloft, self.storm.thrust) = (self.since + 10.0, false, None);
            if let Some(who) = crowd.whose(ZEUS) {
                crowd.strike_pose(who, "prone-back-recover");
            }
            self.particles.trigger("lightning-blast-med", at, None);
        }
        let armored = self.storm.bare <= self.since;
        crowd.ward(ZEUS, armored);
        let arm = usize::from(armored && late);
        if arm != self.storm.armed && !crowd.charging(ZEUS) {
            self.storm.armed = arm;
            crowd.arm(ZEUS, Some(arm));
        }
        if !armored || quiet {
            return crowd.soar(ZEUS, None);
        }
        if (self.since * 10.0).floor() != ((self.since - STEP) * 10.0).floor() {
            let spread = |r: f32| (r - 0.5) * 2.0;
            let spot = (at.0 + spread(self.dice.roll()) * 2.0, at.1 + spread(self.dice.roll()) * 4.0);
            self.particles.trigger("background-invuln-lightning", spot, None);
        }
        let solids = &self.level.solids;
        let seen = clear(solids, at, here);
        let far = distance(at, here);
        if late {
            // Il reste en l'air, dix unités au-dessus de sa cible au moins, et lance la foudre.
            let perch = |x: f32, y: f32| Some((here.0 + x, here.1 - y)).filter(|p| clear(solids, at, *p) && clear(solids, *p, here));
            let side = if at.0 < here.0 { -1.0 } else { 1.0 };
            let old = self.storm.goal.filter(|g| (12.0..32.0).contains(&distance(*g, here)) && g.1 < here.1 - 7.0 && clear(solids, at, *g));
            self.storm.goal = old.or_else(|| perch(side * 20.0, 13.0)).or_else(|| perch(-side * 20.0, 13.0)).or_else(|| perch(side * 12.0, 11.0)).or_else(|| perch(side * 20.0, 3.0));
            let goal = self.storm.goal.unwrap_or_else(|| self.skyway(at, here));
            return crowd.soar(ZEUS, Some((goal, FLY * 0.5)));
        }
        // CombatState.WAYPOINTS : il vole tant qu'il n'a pas rejoint le joueur.
        let level = (at.1 - here.1).abs() < 6.0;
        self.storm.aloft = if self.storm.aloft { !(seen && level && far < 12.0) } else { !seen || far > 35.0 || (at.1 - here.1).abs() > 10.0 };
        if self.storm.aloft {
            let goal = if seen { (here.0 + if at.0 < here.0 { -5.0 } else { 5.0 }, here.1 - 1.0) } else { self.skyway(at, here) };
            return crowd.soar(ZEUS, Some((goal, FLY * 0.75)));
        }
        crowd.soar(ZEUS, None);
        // Zeus-dorublast : un assaut, et la foudre jaillit de sa lance (UseStrikeBeginFrame).
        let way = if at.0 < here.0 { 1.0 } else { -1.0 };
        match self.storm.thrust {
            Some((since, struck)) => {
                if since > 0.25 && !struck {
                    crowd.fling(ZEUS, (way * 30.0, -4.0));
                    self.storm.thrust = Some((since + STEP, true));
                } else if since > 0.25 && far < 7.0 {
                    if let Some(blast) = self.storm.blasts.map(|b| b[1]) {
                        crowd.burst(ZEUS, blast, ((at.0 + here.0) / 2.0, here.1 - 1.0), "lightning-bolt01");
                    }
                    self.storm.thrust = None;
                } else {
                    self.storm.thrust = Some((since + STEP, struck)).filter(|t| t.0 < 0.8);
                }
            }
            None if self.storm.lunge <= self.since && seen && level && (6.0..20.0).contains(&far) && play.fighter.alive() => {
                if let Some(who) = crowd.whose(ZEUS) {
                    crowd.strike_pose(who, "special-airlunge");
                }
                (self.storm.thrust, self.storm.lunge) = (Some((0.0, false)), self.since + 6.0);
            }
            None => {}
        }
    }

    /// Prochaine étape d'un vol vers `to`.
    fn skyway(&mut self, at: Vec2, to: Vec2) -> Vec2 {
        if self.storm.way.0 <= self.since {
            let who = Walker { flies: true, jumps: true, climbs: true, swims: false };
            let way = self.level.paths.route(at, to, who, &self.level.solids);
            self.storm.way = (self.since + 2.0, way.into_iter().map(|i| self.level.paths.points[i].at).collect());
        }
        while self.storm.way.1.first().is_some_and(|p| distance(*p, at) < 4.0) {
            self.storm.way.1.remove(0);
        }
        self.storm.way.1.first().copied().unwrap_or(at)
    }

    /// Un veilleur apporte de quoi percer la protection de Zeus : sa foudre, puis un bouclier qui la lui renvoie.
    fn herald(&mut self, play: &Play, crowd: &mut Crowd, keep: &Keep, late: bool) {
        let gift = if late { MIRROR } else { SPARK };
        let now = crowd.standing(WATCHMAN);
        for (_, at) in self.storm.watch.iter().filter(|(i, _)| !now.iter().any(|(j, _)| j == i)) {
            let mut always = vec![gift.to_string()];
            if self.dice.roll() < 0.4 {
                always.push(GIFTS[2].to_string());
            }
            self.loot.spill(&Spill { at: *at, always, ..Spill::default() }, &keep.bag);
        }
        self.storm.watch = now;
        // StartOn : l'étincelle crépite là où elle est tombée.
        for spark in self.loot.left().filter(|l| l.classfile == SPARK) {
            self.particles.trigger("lightning-weapon", spark.position, Some(self.since));
            self.level.glow(spark.position, 12.0, 0.3);
        }
        let held = [&keep.bag.weapon().ware.classfile, &keep.bag.shield().ware.classfile].into_iter().any(|c| c.as_str() == gift);
        if self.storm.bare > self.since || held || !self.storm.watch.is_empty() || self.loot.left().any(|l| l.classfile == gift) {
            return;
        }
        let spots: Vec<Vec2> = self.level.spots("z").into_iter().filter(|p| distance(*p, play.body.position) > 15.0).collect();
        if !spots.is_empty() && crowd.summon(WATCHMAN, spots[self.dice.below(spots.len())]) {
            crowd.arm(WATCHMAN, None);
            self.heeded = self.story.turn.wrapping_sub(1);
        }
    }

    /// LightningArea : l'air crépite quatre secondes, puis la foudre tombe là.
    fn thunder(&mut self, content: &Path, play: &Play, crowd: &mut Crowd) {
        if self.storm.blasts.is_none() {
            let read = |class: &str| objects::load_class(content, class).and_then(|c| Explosion::read(&c));
            let Some((area, mut lance)) = read("Special/LightningArea").zip(read("WeaponsEnemies/Zeus-dorublast")) else { return };
            // Un coup de lance blesse de plein fouet : vingt points, et non selon la distance.
            lance.damage *= 0.4;
            self.storm.blasts = Some([area, lance]);
            self.storm.bolts = (0..self.level.storms.len()).map(|_| (self.since + 4.0 + self.dice.roll() * 6.0, None)).collect();
        }
        let here = play.body.position;
        for i in 0..self.storm.bolts.len() {
            let (center, half) = self.level.storms[i];
            // OffScreen : rien ne tombe loin du joueur.
            if (center.0 - here.0).abs() > 55.0 + half.0 || (center.1 - here.1).abs() > 35.0 + half.1 {
                continue;
            }
            let (when, spot) = self.storm.bolts[i];
            if let Some(at) = spot {
                let left = when - self.since;
                let beat = (2.0 / left.max(0.05)).clamp(1.0, 30.0);
                if (self.since * beat * 4.0).floor() != ((self.since - STEP) * beat * 4.0).floor() {
                    self.particles.trigger("lightning-charge", at, None);
                }
                self.level.glow(at, 12.0, 0.3 * (1.0 - left / WARNING).max(0.0));
            }
            if when > self.since {
                continue;
            }
            self.storm.bolts[i] = match spot {
                None => {
                    let mut within = |c: f32, h: f32| c + (self.dice.roll() * 2.0 - 1.0) * h;
                    let at = (within(center.0, half.0), within(center.1, half.1));
                    noise::cue("FX_TimedLightning", at);
                    (self.since + WARNING, Some(at))
                }
                Some(at) => {
                    if let Some(blast) = self.storm.blasts.map(|b| b[0]) {
                        crowd.quakes.push((blast, at, xnb2png::shots::Owner::Level, "lightning-bolt01".to_string()));
                    }
                    (self.since + 3.0 + self.dice.roll() * 7.0, None)
                }
            };
        }
    }

    /// Passé certaines portes, Zeus raconte les âges de l'humanité pendant que la caméra traverse la forteresse.
    fn ages(&mut self, play: &Play, keep: &Keep) {
        let here = play.body.position;
        let first = self.since <= STEP * 1.5;
        for n in 0..6 {
            if self.storm.heard[n] || !self.story.holds(&keep.saga, None, &format!("ZeusTalk{}", n + 1)) {
                continue;
            }
            self.storm.heard[n] = true;
            if first {
                continue;
            }
            self.autosave = true;
            self.storm.pan = Some((self.storm.at, PANS[n]));
            let text = self.dialogs.as_ref().and_then(|d| dialogue::load(d, "conversations\\zeus\\zeus-level"));
            self.storm.voice = text.map(|t| Chat::new(t, Some(&(n + 1).to_string()), None));
        }
        self.storm.at = here;
        if let Some((at, speed)) = self.storm.pan {
            let far = distance(at, here);
            self.frozen = far >= 10.0;
            let u = (speed * STEP / far.max(0.1)).min(1.0);
            let at = (at.0 + (here.0 - at.0) * u, at.1 + (here.1 - at.1) * u);
            self.gaze = ((at.0 * UNIT, at.1 * UNIT), 1.0);
            self.storm.pan = self.frozen.then_some((at, speed));
        }
        if let Some(chat) = &mut self.storm.voice {
            chat.step(STEP);
            if chat.state == State::Over {
                self.storm.voice = None;
            }
        }
    }
}
