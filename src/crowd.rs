//! Personnages non joueurs : repos, combat contre le joueur, santé et mort.
use crate::bones::Bones;
use crate::chatter::{faces, Moment, Seen, Tongue};
use crate::water::{self, Pool};
use crate::beasts::{footing, Beast, Jaws, Order, Sense};
use crate::actors::{self, Fixed, Hero, Kind as Nature, Limb, Npc};
use crate::loot::{Dice, Spill};
use crate::spawners::{Spawner, VIEW};
use crate::memory::{Memory, Person};
use crate::shots::{Ammo, Explosion, Launch, Owner, SNARE_TIME};
use crate::character::{Skin, Traits};
use crate::combat::{self, Blow, Fighter, Moves, Outcome, Stance, Target, Wants, difficulty};
use crate::equipment::Equipment;
use crate::game::{Play, MAX_TUMBLE, TUMBLE_FORCE};
use crate::level::{UNIT, WATCHMAN};
use crate::noise::{self, Bank, Noise, Throat};
use crate::physics::{support, underfoot, Body, Kind, Polygon, Solid, Vec2, STEP};
use crate::player::Player;
use crate::scene::Frame;
use crate::sentry::{self, Model, Turret};
use crate::errands::{Follow, Legs, Stride};
use crate::feuds::{self, Deeds, Mood};
use crate::story::{Event, Talk};
use crate::waypoints::{clear, distance, Graph, Walker};
use std::collections::HashMap;
use std::rc::Rc;

/// BodyRemoveTime, dont les 2,5 dernières secondes en fondu.
const BODY_TIME: f32 = 10.0;
const FADE: f32 = 2.5;
/// Cible numéro 0 : le joueur. Les autres suivent, dans l'ordre du niveau.
const PLAYER: usize = 0;
/// Qui vole va partout où mènent les points de passage.
const FLYER: Walker = Walker { flies: true, jumps: true, climbs: true, swims: false };
/// CharacterClass : BaseMovementForce, Maxspeed_Running et Maxspeed_Walking.
const FORCE: f32 = 4465.0;
const RUN: f32 = 15.0;
const WALK: f32 = 7.0;
/// Il abandonne la poursuite au-delà (FocusLostDistance habituel).
const LOST: f32 = 50.0;
/// D'où l'on enfourche une monture.
const REACH: f32 = 7.0;
/// Un combat s'entend, et effraie, d'aussi loin.
const NOISE: f32 = 25.0;
/// CharacterCheckTime : on choisit sa cible de temps à autre, chacun à son tour.
const WATCH: usize = 12;
/// Au-delà (et des trois cinquièmes en hauteur), on est hors de vue, et l'on se tait.
const EARSHOT: f32 = 50.0;
/// Une explosion s'entend de loin.
const BANG: f32 = 50.0;
/// AIThreatLevel : une arme qui fait moins de dégâts n'effraie pas un loup.
const THREAT: f32 = 7.0;

/// Il en veut au joueur : quand et où il l'a vu en dernier (FindCharacterLastSeen et FindCharacterPosition).
#[derive(Clone, Copy)]
struct Hunt {
    seen: f32,
    trail: Vec2,
    sees: bool,
    /// LOSTENEMY : il fouille les environs.
    roam: Option<Vec2>,
}

struct Foe<'a> {
    /// DisableAirControl : jusque-là, le coup d'un géant l'emporte.
    adrift: f32,
    animation: Player<'a>,
    fighter: Fighter<'a>,
    gear: Equipment,
    /// L'arme qu'il n'a pas en main.
    other: Option<Equipment>,
    /// Corps physique, créé quand il marche ou reçoit un coup : d'ici là, la position du niveau fait foi.
    body: Option<Body>,
    /// Centre, en unités du monde.
    position: Vec2,
    facing_left: bool,
    stance: Stance<'a>,
    angry: bool,
    next_attack: f32,
    /// Sens de la marche : -1, 0 ou 1.
    heading: f32,
    /// Tangente du sol vers la droite ; None en l'air.
    ground: Option<Vec2>,
    /// Son butin est déjà tombé.
    looted: bool,
    /// C'est une sentinelle.
    turret: Option<Turret>,
    /// C'est un animal.
    beast: Option<Beast>,
    /// Sa fiche, telle que l'histoire la laisse : invulnérable, immortel, distance d'attaque.
    traits: Traits,
    /// L'histoire ne l'a pas encore appelé, ou l'a renvoyé.
    absent: bool,
    /// InvisibleUnlessTriggered.
    hidden: bool,
    /// Geste de corps entier de celui qui parle.
    acting: Option<usize>,
    /// Geste imposé par un événement, et jusqu'à quand.
    pose: Option<(usize, f32)>,
    /// Sentinelle désactivée.
    idle: bool,
    /// Dialogues tenus, par UseClass.
    said: HashMap<i32, u32>,
    legs: Legs,
    /// Buts que l'histoire lui laisse, par rang dans sa fiche, et où ils sont.
    tasks: Vec<(usize, Vec2)>,
    /// Celui qu'il poursuit, et s'il y est arrivé.
    errand: Option<usize>,
    /// Allure imposée par un scénario.
    haste: Option<f32>,
    arrived: bool,
    /// Il peut suivre le joueur, et il le suit.
    leash: Option<Follow>,
    following: bool,
    /// Il s'est levé et ne reprend plus sa pose du début.
    up: bool,
    /// Allure voulue, saut ou escalade de ce pas.
    brisk: bool,
    stride: Stride,
    /// En plein saut : il passe au travers des plateformes.
    sailing: bool,
    /// Règles que l'histoire laisse valoir, par rang dans sa fiche, et s'il est permis de s'en prendre à lui.
    feuds: Vec<usize>,
    spared: bool,
    /// Celui qu'il combat, hors du joueur, et selon quelle règle.
    prey: Option<(usize, usize)>,
    /// Dernier personnage qui l'a blessé (PLAYER, ou son rang + 1).
    grudge: Option<usize>,
    /// Il fuit jusqu'à cet instant, vers cet endroit, loin de celui-là.
    scared: Option<(f32, Option<Vec2>, Vec2)>,
    /// Il s'est éloigné : il rentrera chez lui.
    strayed: bool,
    /// AIState du début.
    mood: String,
    /// Sorti d'un lieu d'apparition, il reste même quand le joueur s'éloigne.
    stays: bool,
    /// Squelette : ses os, une fois brisé.
    bones: Option<Bones>,
    /// Dans l'eau, vers où il nage.
    swims: Option<Vec2>,
    /// Chemin sous l'eau d'un triton, et quand il le cherchera de nouveau.
    lane: (f32, Vec<usize>),
    /// Corde d'une barque qu'il grimpe, par rang parmi les solides.
    rope: Option<usize>,
    /// Quand il quitte le niveau (RemoveTime), et s'il l'a quitté pour de bon.
    leaves: Option<f32>,
    left: bool,
    /// Encore une statue, dans cette pose.
    stone: Option<usize>,
    /// Il va frapper le sol à cet instant ; et quand il recommencera.
    pounds: Option<f32>,
    next_pound: f32,
    /// Roulade en cours : son terme et son sens ; et quand il songera à la prochaine (NextAIRollCheck).
    tumble: Option<(f32, f32)>,
    next_tumble: f32,
    /// Sa monture, et où elle le porte.
    mount: Option<usize>,
    seat: Option<(Vec2, bool)>,
    /// Il vole vers là, à cette vitesse.
    wings: Option<(Vec2, f32)>,
    /// LastAttacker : le joueur l'a blessé en dernier.
    prize: bool,
    /// Il s'en va par là, et ne reviendra pas.
    exile: Option<Vec2>,
    /// Il se laisse tomber d'une plateforme jusqu'à cet instant.
    drops: f32,
    /// Il contourne ce qui l'en empêche : jusqu'à quand, et de quel côté.
    detour: (f32, f32),
    /// Sa dernière cible.
    mark: Option<Vec2>,
    /// Ce qu'il dit au passage, et le geste qu'il fait : de tout le corps, ou du buste.
    tongue: Tongue,
    tic: Option<usize>,
    waves: bool,
    hunt: Option<Hunt>,
    /// Méfaits qu'il punit, par rang dans sa fiche, et quand il réagira à celui qu'il voit.
    crimes: Vec<usize>,
    alarm: Option<f32>,
    /// Jusque-là, il se dit qu'il abandonne.
    sulks: f32,
}

/// Ce qu'un combattant voit de l'autre.
#[derive(Clone, Copy)]
struct Rival {
    at: Vec2,
    /// Il arme ou porte un coup.
    threat: bool,
    /// Son arme mérite qu'on l'esquive (AIThreatLevel).
    armed: bool,
    alive: bool,
}

/// Santé d'un adversaire à montrer : centre (pixels), demi-hauteur (pixels), part restante, opacité.
pub struct Bar {
    pub position: (f32, f32),
    pub below: f32,
    pub health: f32,
    pub alpha: f32,
}

/// Les personnages d'un niveau.
pub struct Crowd<'a> {
    hero: &'a Hero,
    npcs: &'a [Npc],
    foes: Vec<Foe<'a>>,
    /// Tous attaquent à vue, même ceux qu'il faudrait provoquer.
    hostile: bool,
    paths: Rc<Graph>,
    pools: Vec<Pool>,
    /// La monture du joueur.
    steed: Option<usize>,
    /// Le joueur écoute quelqu'un : personne ne l'attaque.
    pub truce: bool,
    tick: usize,
    /// Nuages laissés par les petites bêtes tuées : effet et lieu.
    pub puffs: Vec<(&'static str, Vec2)>,
    /// Ce qu'entraînent les morts : personnage et événement.
    pub dirges: Vec<(i32, Event)>,
    /// Ceux qui viennent d'arriver où ils allaient, et ce que cela entraîne.
    pub arrivals: Vec<(i32, Event)>,
    /// Coups portés au sol : souffle, lieu, qui et effet.
    pub quakes: Vec<(Explosion, Vec2, Owner, String)>,
    /// On tient un dialogue : les autres se taisent. Le joueur est dans une zone surveillée. On veut des sous-titres.
    pub talking: bool,
    pub menaced: bool,
    pub captions: bool,
    /// Ce que fait le joueur ; ses pièces, et s'il a déjà été arrêté il y a peu.
    pub trespass: bool,
    picking: f32,
    breaking: f32,
    pub purse: u32,
    pub amnesty: bool,
    /// Gorges qui parlent encore.
    pub uttering: Vec<u32>,
    dice: Dice,
    clock: f32,
    /// OverallNextGestureTime, et GlobalNextUse de chaque geste.
    hush: f32,
    worn: HashMap<u64, f32>,
}

impl<'a> Crowd<'a> {
    pub fn new(hero: &'a Hero, npcs: &'a [Npc], hostile: bool, paths: Rc<Graph>) -> Self {
        let foes = npcs.iter().enumerate().map(|(i, npc)| {
            let mut foe = Foe::new(hero, npc, i);
            if npc.dormant {
                foe.looted = true;
                foe.absent = npc.pool.is_some();
                foe.fighter.retire();
            } else if npc.summoned() {
                foe.enlist(npc);
            }
            foe
        });
        Crowd { hero, npcs, foes: foes.collect(), hostile, paths, pools: vec![], steed: None, truce: false, tick: 0, puffs: vec![], dirges: vec![], arrivals: vec![], quakes: vec![], talking: false, menaced: false, trespass: false, picking: 0.0, breaking: 0.0, purse: 0, amnesty: false, captions: false, uttering: vec![], dice: Dice::new(npcs.len() as u64 + 77), clock: 0.0, hush: 0.0, worn: HashMap::new() }
    }

    /// Avec ou sans sous-titres, et de quoi tirer leurs paroles au sort.
    pub fn voiced(mut self, captions: bool, seed: u64) -> Self {
        (self.captions, self.dice) = (captions, Dice::new(seed));
        self
    }

    /// Avec les eaux du niveau.
    pub fn bathed(mut self, pools: Vec<Pool>) -> Self {
        self.pools = pools;
        self
    }

    /// La mer a bougé.
    pub fn bathe(&mut self, pools: &[Pool]) {
        self.pools.clear();
        self.pools.extend_from_slice(pools);
    }

    /// Monture à portée de main, arrêtée ou au pas : son rang et le point au-dessus d'elle (pixels).
    pub fn mountable(&self, at: Vec2, solids: &[Solid]) -> Option<(usize, (f32, f32))> {
        let free = |i: &usize| {
            let foe = &self.foes[*i];
            let slow = foe.body.as_ref().is_none_or(|b| b.velocity.0.abs() <= 10.0);
            self.npcs[*i].traits.ridable && foe.fighter.alive() && !foe.absent && !foe.hidden && slow && distance(foe.position, at) < REACH && !self.foes.iter().any(|f| f.mount == Some(*i) && f.fighter.alive()) && clear(solids, at, foe.position)
        };
        let i = (0..self.foes.len()).filter(free).min_by(|a, b| distance(self.foes[*a].position, at).total_cmp(&distance(self.foes[*b].position, at)))?;
        let p = self.foes[i].position;
        Some((i, (p.0 * UNIT, (p.1 - self.npcs[i].spawn.size.1 / 2.0) * UNIT)))
    }

    /// Ce que voit la sentinelle `i`. Ennemie : le joueur ou ses sentinelles ; alliée : ce qui
    /// menace le joueur de près (ses civils, le jeu les viserait aussi).
    fn quarry(&self, i: usize, play: &Play, solids: &[Solid]) -> Option<Vec2> {
        let (foe, npc) = (&self.foes[i], &self.npcs[i]);
        let (at, friend) = (foe.position, npc.traits.team == play.team());
        let distance = |p: Vec2| (p.0 - at.0).hypot(p.1 - at.1);
        let hero = play.body.position;
        let others = self.foes.iter().zip(self.npcs).enumerate().filter(|(j, (f, n))| {
            let threat = if friend { f.angry || f.turret.is_some() || self.hostile || f.traits.attacks_within.is_some() } else { n.summoned() };
            let close = !friend || ((f.position.0 - hero.0).abs() < sentry::ESCORT && (f.position.1 - hero.1).abs() < sentry::ESCORT);
            *j != i && f.fighter.alive() && n.traits.team != npc.traits.team && !f.traits.untouchable && threat && close
        });
        if foe.idle {
            return None;
        }
        let player = (!friend && play.fighter.alive()).then_some(hero);
        let clear = |p: &Vec2| !solids.iter().any(|s| s.opaque() && s.shape.crossed(at, *p));
        let all = others.map(|(_, (f, _))| f.position).chain(player).filter(|p| distance(*p) < npc.traits.sight);
        all.filter(clear).min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
    }

    /// ControlsFunc.SetFocus : à la manette, l'adversaire le plus proche du côté où l'on regarde, s'il est en vue.
    pub fn focus(&self, play: &Play, solids: &[Solid]) -> Option<Vec2> {
        let (at, left) = (play.body.position, play.facing_left());
        let wanted = |(foe, npc): (&Foe, &Npc)| {
            let (far, ahead) = (distance(foe.position, at), (foe.position.0 < at.0) == left);
            let rival = npc.traits.team != play.team() && (foe.angry || self.hostile || foe.traits.attacks_within.is_some());
            let there = foe.fighter.alive() && !foe.absent && !foe.hidden && !foe.traits.untouchable;
            (rival && there && ahead && (1.0..40.0).contains(&far) && clear(solids, at, foe.position)).then_some((foe.position, far))
        };
        self.foes.iter().zip(self.npcs).filter_map(wanted).min_by(|a, b| a.1.total_cmp(&b.1)).map(|f| f.0)
    }

    /// Sentinelles du joueur encore debout.
    pub fn followers(&self) -> usize {
        self.foes.iter().zip(self.npcs).filter(|(f, n)| n.summoned() && f.fighter.alive()).count()
    }

    /// Un compagnon paraît, au sol sous `at` : sentinelle sortie de son coffret, guerrier, loup ou faucons.
    pub fn deploy(&mut self, class: &str, at: Vec2, facing_left: bool, solids: &[Solid]) -> bool {
        // CharacterSpawnOnRemoveCount.
        let mut left = if class.contains("hawk") { 3 } else { 1 };
        let mut came = false;
        for i in 0..self.npcs.len() {
            let (npc, foe) = (&self.npcs[i], &self.foes[i]);
            if left == 0 {
                break;
            }
            if !npc.summoned() || npc.spawn.class != class || foe.fighter.alive() || !foe.gone() {
                continue;
            }
            let x = at.0 + (left - 1) as f32 * 2.5;
            let x = if clear(solids, (at.0, at.1 - 2.0), (x, at.1 - 2.0)) { x } else { at.0 };
            let floor = support(solids, x, at.1 - 3.0, at.1 + 20.0).unwrap_or(at.1);
            self.foes[i] = Foe { position: (x, floor - npc.spawn.size.1 / 2.0 - 0.05), facing_left, ..Foe::new(self.hero, npc, i) };
            self.foes[i].enlist(npc);
            // Une visite précédente a pu l'abîmer ; celui-ci est neuf.
            self.foes[i].fighter.health = npc.traits.health;
            (left, came) = (left - 1, true);
        }
        came
    }

    /// Fait paraître ceux que réclament les lieux d'apparition, et rentrer ceux qu'on a semés.
    /// Vrai si quelqu'un est venu : l'histoire doit le mettre au courant.
    pub fn populate(&mut self, spawners: &mut [Spawner], hero: Vec2, first: bool, dice: &mut Dice, holds: impl Fn(&str) -> bool) -> bool {
        for (foe, _) in self.foes.iter_mut().zip(self.npcs).filter(|(f, n)| n.pool.is_some() && !f.absent) {
            let far = distance(foe.position, hero) > VIEW + 15.0;
            if (far && !foe.stays) || foe.gone() {
                foe.dismiss();
            }
        }
        let fighting = !self.calm(hero);
        let mut came = false;
        for spawner in spawners {
            spawner.brood.retain(|&i| !self.foes[i].absent && self.foes[i].fighter.alive());
            let alive = |class: &str| self.foes.iter().zip(self.npcs).filter(|(f, n)| n.spawn.class == class && f.fighter.alive() && !f.absent && (f.stays || distance(f.position, hero) < VIEW)).count();
            for birth in spawner.step(hero, first, fighting, dice, &holds, alive) {
                let Some(i) = self.npcs.iter().zip(&self.foes).position(|(n, f)| f.absent && n.pool.as_ref() == Some(&birth.pool)) else { continue };
                self.foes[i] = Foe { position: birth.at, stays: birth.stays, facing_left: birth.at.0 > hero.0, ..Foe::new(self.hero, &self.npcs[i], i) };
                self.foes[i].wake(&self.npcs[i]);
                spawner.brood.push(i);
                came = true;
            }
        }
        came
    }

    /// Un pas de 1/60 s : chacun agit, puis les coups s'échangent avec le joueur.
    pub fn update(&mut self, solids: &[Solid], play: Option<&mut Play<'a>>) {
        let seen: Vec<Option<Vec2>> = match &play {
            Some(play) => (0..self.foes.len()).map(|i| self.foes[i].turret.as_ref().filter(|_| self.foes[i].fighter.alive() && !self.truce).and_then(|_| self.quarry(i, play, solids))).collect(),
            None => vec![None; self.foes.len()],
        };
        let truce = self.truce;
        if let Some(play) = play.as_deref() {
            self.watch_out(play, solids);
            self.track(play, solids);
        }
        // Où sont les cibles, et si elles menacent.
        let rivals: Vec<Rival> = self.foes.iter().map(|f| Rival { at: f.position, threat: f.fighter.charge > 0.05 || f.fighter.striking, armed: f.gear.arms.damage >= THREAT, alive: f.fighter.alive() }).collect();
        // Où chaque monture porte son cavalier ; morte, elle le laisse à pied.
        for i in 0..self.foes.len() {
            if self.foes[i].mount.is_some_and(|j| !self.foes[j].fighter.alive() || self.foes[j].absent) {
                (self.foes[i].mount, self.foes[i].up) = (None, true);
                self.foes[i].wake(&self.npcs[i]);
            }
        }
        let seats: Vec<Option<(Vec2, bool)>> = self.foes.iter().map(|f| f.mount.filter(|_| f.fighter.alive()).map(|j| self.saddle(j))).collect();
        let sense = play.as_ref().filter(|_| !truce).map(|play| Sense { hero: play.body.position, alive: play.fighter.alive(), noise: play.noise(), threat: play.gear.arms.damage >= THREAT, hostile: self.hostile });
        let wet = play.as_ref().is_some_and(|p| water::depth(&self.pools, p.body.position, p.size().1).is_some_and(|d| d.0 > 0.0));
        for (i, (foe, npc)) in self.foes.iter_mut().zip(self.npcs).enumerate() {
            if foe.beast.is_some() {
                // Une bête peut chasser autre chose que le joueur.
                let prey = foe.prey.map(|(j, rule)| (rivals[j], npc.part.feuds[rule].lost));
                if let Some(event) = foe.roam(npc) {
                    self.arrivals.push((npc.spawn.id, event));
                }
                if let (Some(beast), true) = (&mut foe.beast, npc.look.kind.swims()) {
                    beast.deep = water::depth(&self.pools, foe.position, npc.spawn.size.1).map(|d| d.0).filter(|d| *d > 0.0);
                }
                let hero = play.as_ref().filter(|p| p.fighter.alive()).map(|p| p.body.position);
                if let (Some(beast), Some(hero), true) = (&mut foe.beast, hero, npc.summoned()) {
                    // Sans proie, il revient près du joueur.
                    let way = beast.goal.filter(|g| distance(*g, hero) < 6.0).unwrap_or(hero);
                    beast.goal = Some(way).filter(|_| prey.is_none() && distance(hero, foe.position) > 9.0);
                }
                let sense = sense.map(|s| Sense { alive: s.alive && !npc.summoned(), ..s });
                let sense = sense.map(|s| Sense { alive: s.alive && (!npc.traits.aquatic || wet || npc.look.kind == Nature::Hippocamp), ..s });
                let order = play.as_ref().and_then(|p| p.order(i));
                foe.prowl(npc, self.hero, sense.as_ref(), prey, order, &self.paths, solids);
                // BuoyancyController : chiens, cerfs et petites bêtes se noient.
                let drowned = foe.body.is_some() && foe.fighter.alive() && npc.look.kind != Nature::Bird && !npc.look.kind.swims() && !npc.traits.dry;
                if drowned && water::depth(&self.pools, foe.position, npc.spawn.size.1).is_some_and(|d| d.0 > 0.0) {
                    foe.kill(npc);
                }
                continue;
            }
            if foe.turret.is_some() {
                foe.stand(npc, self.hero, seen[i], solids);
                continue;
            }
            foe.heading = 0.0;
            if let Some(pose) = foe.stone {
                foe.animation.transition_to(pose, 0.0);
                foe.stance = foe.fighter.advance(&mut foe.animation, 1.0, &foe.gear.arms);
                continue;
            }
            foe.seat = seats[i];
            let hero = play.as_ref().filter(|p| p.fighter.alive()).map(|p| p.body.position);
            if foe.rebuild(npc, self.hero, hero, solids) {
                continue;
            }
            if let Some(event) = foe.travel(npc, hero, truce, &self.paths, solids) {
                self.arrivals.push((npc.spawn.id, event));
            }
            if npc.traits.winged.is_some() {
                foe.wings = None;
            }
            let wants = match &play {
                _ if foe.exile.is_some() || foe.errand.is_some() || foe.following || foe.scared.is_some() => Wants::default(),
                Some(play) if !truce => {
                    let player = Rival { at: play.body.position, threat: play.fighter.charge > 0.05 || play.fighter.striking, armed: play.gear.arms.damage >= THREAT, alive: play.fighter.alive() && (wet || !npc.traits.aquatic) };
                    let prey = foe.prey.map(|(j, _)| rivals[j]);
                    foe.decide(npc, self.hero.moves_of(npc), prey.unwrap_or(player), prey.is_some(), npc.traits.team == play.team(), &self.paths, solids, self.hostile, i)
                }
                _ => {
                    (foe.heading, foe.stride) = (0.0, Stride::Stay);
                    Wants::default()
                }
            };
            foe.hover(npc, i);
            foe.thread(npc, &self.paths, solids);
            foe.step(npc, self.hero, wants, &self.pools, solids);
            // Un dieu meurt : l'effet part à l'image « goddeath » de son animation.
            if let (true, Some(death)) = (npc.traits.divine, &foe.fighter.death) {
                let moves = self.hero.moves_of(npc);
                let key = moves.find("divine_goddeath").map(|i| &moves.anims[i]).and_then(|a| Some(a.keyframes.iter().find(|k| k.trigger == "goddeath")?.frame as f32 / a.frame_rate.max(1) as f32));
                let age = foe.fighter.time - death.at;
                if key.is_some_and(|k| age >= k && age - STEP < k) {
                    self.puffs.push(("goddeath", foe.position));
                }
            }
            if let Some(stomp) = npc.stomp.as_ref().filter(|_| foe.fighter.alive() && foe.pounds.is_some_and(|t| t <= foe.fighter.time)) {
                foe.pounds = None;
                self.quakes.push((stomp.blast, (foe.position.0, foe.position.1 + npc.spawn.size.1 * 0.45), Owner::Foe(i), stomp.effect.clone()));
            }
        }
        if !truce {
            self.brawl();
        }
        let Some(play) = play else { return };
        self.steed = play.steed();
        if let Some(i) = self.steed {
            let (seat, left) = self.saddle(i);
            let speed = self.foes[i].body.as_ref().map_or((0.0, 0.0), |b| b.velocity);
            let swims = self.npcs[i].look.kind.swims();
            play.sit((self.foes[i].fighter.alive() && !self.foes[i].absent).then_some((seat, speed, swims.then_some(left))));
        }
        self.chatter(play, solids);
        let player_limbs = play.limbs();
        for (i, (foe, npc)) in self.foes.iter_mut().zip(self.npcs).enumerate() {
            if npc.traits.team == play.team() || Some(i) == self.steed || foe.gone() || truce || foe.stone.is_some() {
                continue;
            }
            let limbs = foe.limbs(npc, self.hero);
            // Le joueur frappe.
            if play.fighter.striking {
                let (center, left, speed) = (play.body.position, play.facing_left(), play.speed());
                let target = Target {
                    id: i + 1,
                    fighter: &mut foe.fighter,
                    guard: foe.gear.guard.as_mut(),
                    traits: &foe.traits,
                    limbs: &limbs,
                    center: foe.position,
                    facing_left: foe.facing_left,
                    player: false,
                };
                let before = target.fighter.health;
                if let Some(hit) = combat::strike(&mut play.fighter, &play.gear.arms, center, left, speed, target) {
                    foe.drum(before, hit.outcome);
                    foe.struck(npc, hit.force);
                    if hit.outcome != Outcome::Pushed {
                        play.wear += 1.0;
                    }
                    foe.prize |= matches!(hit.outcome, Outcome::Hurt | Outcome::Killed);
                    if let Some(at) = play.fighter.point().filter(|_| npc.traits.colossal && hit.outcome != Outcome::Pushed) {
                        // ExplodeOnMeleeHit de giant_playerspear.
                        self.puffs.push(("lightning-bolt01", at));
                        foe.adrift = foe.fighter.time + 1.0;
                        if hit.outcome != Outcome::Blocked {
                            self.puffs.push(("bleed-explosion", at));
                        }
                    }
                }
            }
            // L'adversaire frappe.
            if foe.fighter.striking && foe.fighter.alive() {
                let speed = foe.body.as_ref().map_or(0.0, |b| b.velocity.0.hypot(b.velocity.1));
                let (center, left) = (play.body.position, play.facing_left());
                let (traits, fighter, guard) = play.target();
                let target = Target { id: PLAYER, fighter, guard, traits, limbs: &player_limbs, center, facing_left: left, player: true };
                if let Some(hit) = combat::strike(&mut foe.fighter, &foe.gear.arms, foe.position, foe.facing_left, speed, target) {
                    play.push = (play.push.0 + hit.force.0, play.push.1 + hit.force.1);
                    if let Some(at) = foe.fighter.point().filter(|_| npc.traits.colossal && hit.outcome != Outcome::Pushed) {
                        self.puffs.push(("impact-stomp", at));
                        if hit.outcome != Outcome::Blocked {
                            self.puffs.push(("bleed-explosion", at));
                        }
                    }
                }
            }
        }
    }

    /// CheckForCharacters : à chacun sa cible parmi les autres, et ses frayeurs.
    fn watch_out(&mut self, play: &Play, solids: &[Solid]) {
        self.tick = self.tick.wrapping_add(1);
        let hero = play.body.position;
        for i in 0..self.foes.len() {
            let (foe, npc) = (&self.foes[i], &self.npcs[i]);
            // Une cible qui n'est plus là est oubliée aussitôt.
            let gone = foe.prey.is_some_and(|(j, _)| !self.foes[j].fighter.alive() || self.foes[j].hidden);
            if npc.part.feuds.is_empty() || (i % WATCH != self.tick % WATCH && !gone) {
                continue;
            }
            let idle = !foe.fighter.alive() || self.truce || foe.turret.is_some() || distance(foe.position, hero) > 110.0;
            let fit = foe.fighter.health / foe.fighter.max_health;
            let open: Vec<usize> = foe.feuds.iter().copied().filter(|r| npc.part.feuds[*r].holds(foe.position, hero, fit)).collect();
            if idle || open.is_empty() {
                self.foes[i].prey = None;
                continue;
            }
            let others = || self.foes.iter().zip(self.npcs).enumerate().filter(|(j, (f, _))| *j != i && f.fighter.alive() && !f.absent && !f.hidden);
            let prey = (!foe.gear.arms.hands || foe.beast.is_some()).then(|| {
                let seen = others().filter_map(|(j, (f, n))| {
                    let far = distance(f.position, foe.position);
                    // Un compagnon laisse en paix qui ne menace personne.
                    let fierce = f.angry || f.prey.is_some() || f.turret.is_some() || f.traits.attacks_within.is_some() || f.beast.as_ref().is_some_and(Beast::hunting);
                    if npc.summoned() && (!fierce || distance(f.position, hero) > 60.0) {
                        return None;
                    }
                    let rule = open.iter().rev().copied().find(|r| {
                        let rule = &npc.part.feuds[*r];
                        rule.mood == Mood::Fight
                            && rule.aims(&n.traits.wild.species)
                            && (n.traits.team != npc.traits.team || rule.kin)
                            && far < if foe.prey.is_some_and(|p| p.0 == j) { rule.lost } else { rule.within }
                            && (!rule.avenge || foe.grudge == Some(j + 1))
                    })?;
                    let free = f.errand.is_none() && !f.spared && !f.traits.untouchable;
                    (free && (npc.part.feuds[rule].through || clear(solids, foe.position, f.position))).then_some((rule, far, j))
                });
                feuds::best(seen)
            }).flatten();
            // Le joueur aussi compte : une règle plus tardive, ou à égalité sa proximité, l'emporte.
            let player = open.iter().rev().copied().find(|r| npc.part.feuds[*r].mood == Mood::Fight && npc.part.feuds[*r].aims("player"));
            let near = distance(hero, foe.position);
            let prey = prey.filter(|(rule, far, _)| !foe.angry || !play.fighter.alive() || near > LOST || player.is_some_and(|p| *rule > p || (*rule == p && *far < near)));
            // Ce qu'il craint se bat tout près, ou les siens s'enfuient.
            let fright = (foe.beast.is_none() && foe.scared.is_none() && foe.errand.is_none()).then(|| {
                others().find_map(|(_, (f, n))| {
                    let close = distance(f.position, foe.position) < NOISE;
                    let scares = close && open.iter().any(|r| {
                        let rule = &npc.part.feuds[*r];
                        let cause = match rule.mood {
                            Mood::Fear => !rule.avenge && (f.angry || f.prey.is_some() || f.fighter.striking),
                            Mood::Panic => f.scared.is_some(),
                            Mood::Fight => false,
                        };
                        cause && rule.aims(&n.traits.wild.species)
                    });
                    (scares && clear(solids, foe.position, f.position)).then_some(f.position)
                })
            }).flatten();
            let foe = &mut self.foes[i];
            if prey.map(|p| p.2) != foe.prey.map(|p| p.0) && prey.is_some() {
                foe.next_attack = foe.next_attack.max(foe.fighter.time + 0.7);
            }
            foe.prey = prey.map(|(rule, _, j)| (j, rule));
            if let Some(from) = fright {
                foe.take_fright(from);
            }
        }
    }

    /// AI.cs : chacun choisit un geste ou une parole selon son humeur et celui qu'il regarde.
    fn chatter(&mut self, play: &Play, solids: &[Solid]) {
        self.clock += STEP;
        let (now, hero) = (self.clock, play.body.position);
        if self.talking {
            // NextGestureAfter.
            self.hush = now + 2.0;
        }
        for i in 0..self.foes.len() {
            let (foe, npc) = (&self.foes[i], &self.npcs[i]);
            if npc.part.lines.is_empty() {
                continue;
            }
            let (dx, dy) = ((foe.position.0 - hero.0).abs(), (foe.position.1 - hero.1).abs());
            let away = dx > EARSHOT || dy > EARSHOT * 0.6 || foe.absent || foe.hidden || foe.turret.is_some() || foe.stone.is_some() || !foe.fighter.alive();
            if away || self.talking || !play.fighter.alive() || now < 1.0 {
                let moves = self.hero.moves_of(npc);
                let foe = &mut self.foes[i];
                if self.talking && foe.tongue.until > now {
                    noise::push(Noise::Hush(foe.fighter.throat));
                }
                (foe.tongue.line, foe.tongue.until, foe.tongue.caption) = (None, 0.0, None);
                foe.rest(npc, moves);
                continue;
            }
            if i % WATCH == self.tick % WATCH {
                self.look_about(i, play, solids);
            }
            self.utter(i);
        }
    }

    /// CheckForCharacters : qui regarde-t-il, et qui a-t-il vu en dernier ?
    fn look_about(&mut self, i: usize, play: &Play, solids: &[Solid]) {
        let (foe, npc, now) = (&self.foes[i], &self.npcs[i], self.clock);
        let hero = play.body.position;
        let state = foe.state(npc);
        // FINDENEMY : il ne voit plus celui qu'il combat.
        let mark = foe.prey.map_or(hero, |(j, _)| self.foes[j].position);
        let sees = distance(mark, foe.position) < LOST && clear(solids, foe.position, mark);
        let old = foe.tongue.gaze.filter(|g| g.1 > now);
        let watched = foe.tongue.target.filter(|t| t.1 > now).map(|t| t.0);
        // NotAfterGesture : il vient de parler, il passe à autre chose.
        let spoken = foe.tongue.until < now && foe.tongue.next > now;
        let pick = |who: usize, at: Vec2, seen: Seen| {
            let rule = foe.tongue.gazes.iter().rev().copied().find(|r| {
                let gaze = &npc.part.gazes[*r];
                gaze.catches(&state, &seen) && !(gaze.once && spoken) && (gaze.most == 0 || foe.tongue.counts.len() < gaze.most) && (seen.known || gaze.behind || faces(foe.position, foe.facing_left, at))
            })?;
            (npc.part.gazes[rule].through || clear(solids, foe.position, at)).then_some((rule, seen.far, who))
        };
        let speed = |v: Vec2| v.0.hypot(v.1);
        let others = self.foes.iter().zip(self.npcs).enumerate().filter(|(j, (f, _))| *j != i && f.fighter.alive() && !f.absent && !f.hidden && !f.spared);
        let others = others.filter(|(_, (f, _))| distance(f.position, foe.position) < 110.0).filter_map(|(j, (f, n))| {
            let velocity = f.body.as_ref().map_or((0.0, 0.0), |b| b.velocity);
            let charging = f.fighter.charge > 0.05 || f.fighter.striking;
            pick(j + 1, f.position, Seen { kind: &n.traits.wild.species, far: distance(f.position, foe.position), speed: speed(velocity), charging, menace: false, known: watched == Some(j + 1) })
        });
        let charging = play.fighter.charge > 0.05 || play.fighter.striking;
        let player = pick(PLAYER, hero, Seen { kind: "player", far: distance(hero, foe.position), speed: speed(play.body.velocity), charging, menace: self.menaced, known: watched == Some(PLAYER) });
        let best = feuds::best(others.chain(player));
        // En plein combat, c'est son adversaire qu'il regarde.
        let fought = (foe.angry || foe.prey.is_some()).then(|| foe.prey.map_or(PLAYER, |(j, _)| j + 1)).filter(|_| sees);
        let target = fought.or(best.map(|b| b.2));
        // Il se tourne vers celui qui l'arrête.
        let turn = best.filter(|b| b.2 == PLAYER && !npc.part.gazes[b.0].aloof && foe.held(npc).is_some() && foe.up && foe.heading == 0.0 && foe.beast.is_none() && !foe.fighter.busy());
        let turn = turn.map(|_| hero.0 < foe.position.0);
        let fresh = best.filter(|b| npc.part.gazes[b.0].afresh && watched != Some(b.2));
        if let Some(left) = turn {
            self.foes[i].facing_left = left;
        }
        let tongue = &mut self.foes[i].tongue;
        (tongue.sees, tongue.hero) = (sees, hero);
        if let Some(who) = target {
            // AISearchTime, et deux secondes et demie.
            tongue.target = Some((who, now + 15.5));
        }
        tongue.gaze = best.map(|(rule, ..)| (rule, now + 0.25 + npc.part.gazes[rule].off)).or(old);
        if fresh.is_some() {
            (tongue.line, tongue.next) = (None, 0.0);
        }
    }

    /// Le geste en cours, le suivant, et ce qu'il fait entendre.
    fn utter(&mut self, i: usize) {
        let (npc, now) = (&self.npcs[i], self.clock);
        let moves = self.hero.moves_of(npc);
        let tongue = &mut self.foes[i].tongue;
        tongue.gaze = tongue.gaze.filter(|g| g.1 > now);
        let (foe, lines) = (&self.foes[i], &npc.part.lines);
        let state = foe.state(npc);
        let steady = state == foe.tongue.state;
        let gaze = foe.tongue.gaze.map(|g| &npc.part.gazes[g.0]);
        let target = foe.tongue.target.filter(|t| t.1 > now).map(|t| t.0);
        let far = match target {
            Some(PLAYER) | None => None,
            Some(j) => self.foes.get(j - 1).map(|f| (self.npcs[j - 1].traits.wild.species.as_str(), f.position)),
        };
        let focus = if target == Some(PLAYER) { Some(("player", foe.tongue.hero)) } else { far };
        let cut = foe.tongue.line.is_some_and(|l| !lines[l].suits(&state));
        let idle = foe.tongue.line.is_none() || cut || foe.tongue.next < now;
        let mut line = foe.tongue.line.filter(|_| !cut);
        if steady && idle && self.hush < now && !gaze.is_some_and(|g| g.quiet) {
            let seated = matches!(npc.spawn.state.as_str(), "ONCHAIR" | "SITTING" | "DEAD" | "GROUND") && !foe.up;
            let moment = Moment {
                state: &state,
                focus: focus.map(|(kind, at)| (kind, distance(at, foe.position))),
                upright: !seated,
                armed: !foe.gear.arms.hands,
                talks: !npc.part.talks.is_empty(),
                trespass: self.trespass,
                voice: foe.tongue.voice,
            };
            let worn = |l: &usize| self.worn.get(&lines[*l].key).is_some_and(|t| *t > now);
            let spent = |l: &usize| lines[*l].most > 0 && foe.tongue.counts.get(&lines[*l].class).is_some_and(|n| *n >= lines[*l].most);
            let open: Vec<usize> = foe.tongue.lines.iter().copied().filter(|l| lines[*l].fits(&moment) && !worn(l) && !spent(l)).collect();
            let forced: Vec<usize> = open.iter().copied().filter(|l| lines[*l].forced).collect();
            let open = if forced.is_empty() { open } else { forced };
            line = (!open.is_empty()).then(|| open[self.dice.below(open.len())]);
            // Deux sous-titres de la même humeur ne se couvrent pas.
            if line.is_some_and(|l| !lines[l].constant) && self.foes.iter().any(|f| f.tongue.caption.as_ref().is_some_and(|c| c.1 > now) && f.tongue.state == state) {
                line = None;
            }
        }
        let uttering = self.uttering.contains(&foe.fighter.throat);
        let ready = foe.fighter.charge < 0.1 && !foe.fighter.busy() && foe.tongue.next < now;
        let foe = &mut self.foes[i];
        foe.tongue.state = state;
        (foe.tongue.line, foe.tongue.until) = (line, if cut { 0.0 } else { foe.tongue.until });
        // Le geste dure autant que la voix.
        if foe.tongue.until < now && uttering && (foe.waves || foe.tic.is_some()) && !cut {
            foe.tongue.until = now + 0.1;
        }
        if foe.tongue.caption.as_ref().is_some_and(|c| c.1 <= now) {
            foe.tongue.caption = None;
        }
        if foe.tongue.until > now {
            return;
        }
        foe.rest(npc, moves);
        let Some(line) = line.map(|l| &lines[l]).filter(|l| ready && self.worn.get(&l.key).is_none_or(|t| *t < now)) else { return };
        if self.dice.roll() < line.probability && (foe.beast.is_none() || !line.sound.is_empty()) {
            let still = foe.stride == Stride::Stay && foe.heading == 0.0 && foe.wings.is_none() && foe.seat.is_none();
            let pose = line.animation.as_deref().and_then(|a| moves.find(a)).filter(|_| foe.beast.is_none());
            let length = pose.map_or(0.0, |p| moves.anims[p].duration());
            if let Some(name) = line.animation.as_deref().filter(|_| pose.is_some()) {
                let whole = !name.contains("torso");
                foe.tongue.until = now + length;
                if !whole {
                    (foe.fighter.speech, foe.waves) = (pose, true);
                } else if still && !matches!(npc.spawn.state.as_str(), "ONCHAIR" | "SITTING" | "GROUND") {
                    foe.tic = pose;
                }
            }
            if still && line.look != 0.0 {
                foe.facing_left = line.look < 0.0;
            } else if let Some((_, at)) = focus.filter(|_| still && !line.text.is_empty() && foe.beast.is_none() && !gaze.is_some_and(|g| g.aloof)) {
                foe.facing_left = at.0 < foe.position.0;
            }
            if self.captions && !line.text.is_empty() {
                foe.tongue.caption = Some((line.text.clone(), now + 2.5 + length.max(line.text.len() as f32 / 15.0)));
            }
            if !line.sound.is_empty() {
                if npc.part.voices > 0 && foe.tongue.voice.is_none() {
                    foe.tongue.voice = Some(line.voice.unwrap_or_else(|| self.dice.below(npc.part.voices)));
                }
                let bank = if line.dialog { Bank::Voices } else if line.vocal { Bank::Vocals } else { Bank::Effects };
                let throat = (bank != Bank::Effects).then_some(Throat { id: foe.fighter.throat, polite: false });
                noise::push(Noise::Cue { bank, names: line.cues(foe.tongue.voice), at: Some(foe.position), throat });
                self.hush = now + 3.0;
            }
            if line.rest > 0.0 {
                self.worn.insert(line.key, now + line.rest);
            }
            if line.most > 0 {
                *foe.tongue.counts.entry(line.class).or_default() += 1;
            }
        }
        foe.tongue.next = now + line.next.0 + self.dice.roll() * line.next.1;
    }

    /// Les sous-titres du moment : centre et haut (unités), texte et opacité.
    pub fn subtitles(&self) -> Vec<(Vec2, f32, &str, f32)> {
        let list = self.foes.iter().zip(self.npcs).filter(|(f, _)| f.fighter.alive() && !f.absent);
        list.filter_map(|(f, n)| {
            let (text, until) = f.tongue.caption.as_ref()?;
            let up = if matches!(n.spawn.state.as_str(), "ONCHAIR" | "SITTING") { 0.25 } else { 0.5 };
            Some((f.position, f.position.1 - n.spawn.size.1 * up, text.as_str(), (until - self.clock).clamp(0.0, 1.0)))
        }).collect()
    }

    /// LockPickTime et DestroyObjectTime : il vient de crocheter, ou de briser quelque chose.
    pub fn caught(&mut self, picking: bool, breaking: bool) {
        if picking {
            self.picking = self.clock + 3.0;
        }
        if breaking {
            self.breaking = self.clock + 1.5;
        }
    }

    /// « GuardsPaid » : l'amende est payée, chacun rentre à son poste. Vrai si l'on s'en prenait au joueur.
    pub fn pardon(&mut self) -> bool {
        let mut any = false;
        for (foe, npc) in self.foes.iter_mut().zip(self.npcs).filter(|(f, n)| f.fighter.alive() && f.beast.is_none() && f.turret.is_none() && !n.summoned()) {
            any |= foe.angry;
            foe.relent(npc);
            foe.sulks = 0.0;
        }
        any
    }

    /// Qui voit encore le joueur, qui le cherche, qui renonce (FINDENEMY, LOSTENEMY et RETURN_ENEMYLOST de Human.cs),
    /// et qui le prend sur le fait.
    fn track(&mut self, play: &Play, solids: &[Solid]) {
        let hero = play.body.position;
        if self.truce {
            self.foes.iter_mut().filter_map(|f| f.hunt.as_mut()).for_each(|h| h.seen += STEP);
            return;
        }
        let deeds = Deeds { trespass: self.trespass, picking: self.picking > self.clock, breaking: self.breaking > self.clock, hunted: self.foes.iter().any(|f| f.angry && f.fighter.alive() && f.hunt.is_none_or(|h| h.sees)) };
        let team = self.hero.traits().team;
        for i in (0..self.foes.len()).filter(|i| i % WATCH == self.tick % WATCH) {
            let (foe, npc) = (&self.foes[i], &self.npcs[i]);
            if foe.beast.is_some() || foe.turret.is_some() || foe.stone.is_some() || npc.summoned() || !foe.fighter.alive() || foe.absent || foe.hidden {
                continue;
            }
            let (at, now, far) = (foe.position, foe.fighter.time, distance(foe.position, hero));
            if !foe.angry {
                let crime = (play.fighter.alive() && npc.traits.team != team && foe.scared.is_none()).then(|| {
                    foe.crimes.iter().map(|c| &npc.part.crimes[*c]).find(|c| c.punishes(&deeds) && far < c.within && (c.behind || faces(at, foe.facing_left, hero)) && (c.through || clear(solids, at, hero)))
                }).flatten();
                let foe = &mut self.foes[i];
                foe.hunt = None;
                match crime {
                    Some(crime) if crime.scares => foe.take_fright(hero),
                    Some(crime) if !foe.gear.arms.hands || foe.other.is_some() => {
                        if now >= *foe.alarm.get_or_insert(now + crime.delay) {
                            (foe.angry, foe.alarm) = (true, None);
                            foe.next_attack = foe.next_attack.max(now + 0.5);
                        }
                    }
                    _ => foe.alarm = None,
                }
                continue;
            }
            // IgnoreWalls : rien ne le lui cache.
            let keen = foe.feuds.iter().map(|r| &npc.part.feuds[*r]).any(|f| f.through && f.mood == Mood::Fight && f.aims("player"));
            let sees = play.fighter.alive() && (keen || foe.stays || far < foe.reach(npc) && clear(solids, at, hero));
            // ShareEnemyLocation : les siens le renseignent.
            let told = !sees && play.fighter.alive() && self.foes.iter().zip(self.npcs).any(|(f, n)| f.angry && f.fighter.alive() && f.hunt.is_some_and(|h| h.sees) && n.traits.wild.species == npc.traits.wild.species);
            let gives_up = npc.look.kind == Nature::Human && !npc.traits.aquatic && !npc.traits.top_health && !npc.traits.divine;
            let foe = &mut self.foes[i];
            let fresh = Hunt { seen: now, trail: hero, sees: true, roam: None };
            let hunt = foe.hunt.get_or_insert(fresh);
            if sees || !gives_up {
                *hunt = fresh;
            } else if told {
                *hunt = Hunt { sees: false, ..fresh };
            } else {
                hunt.sees = false;
                if !play.fighter.alive() || now - hunt.seen > npc.traits.search + 2.5 {
                    foe.relent(npc);
                    foe.sulks = now + 3.0;
                    foe.tongue.target = Some((PLAYER, self.clock + 3.0));
                }
            }
        }
    }

    /// Les coups qu'ils se portent entre eux.
    fn brawl(&mut self) {
        for i in 0..self.foes.len() {
            if !self.foes[i].fighter.striking || !self.foes[i].fighter.alive() || self.foes[i].turret.is_some() {
                continue;
            }
            for j in 0..self.foes.len() {
                let (a, b) = (&self.foes[i], &self.foes[j]);
                let prey = a.prey.filter(|p| p.0 == j);
                let other = self.npcs[i].traits.team != self.npcs[j].traits.team || prey.is_some();
                if i == j || !other || b.gone() || b.absent || b.spared || b.stone.is_some() || distance(a.position, b.position) > 15.0 {
                    continue;
                }
                let limbs = b.limbs(&self.npcs[j], self.hero);
                let mut arms = a.gear.arms.clone();
                arms.damage *= prey.map_or(1.0, |(_, rule)| self.npcs[i].part.feuds[rule].harm);
                let Ok([foe, victim]) = self.foes.get_disjoint_mut([i, j]) else { continue };
                let speed = foe.body.as_ref().map_or(0.0, |b| b.velocity.0.hypot(b.velocity.1));
                let (at, left) = (victim.position, victim.facing_left);
                let target = Target { id: j + 1, fighter: &mut victim.fighter, guard: victim.gear.guard.as_mut(), traits: &victim.traits, limbs: &limbs, center: at, facing_left: left, player: false };
                if let Some(hit) = combat::strike(&mut foe.fighter, &arms, foe.position, foe.facing_left, speed, target) {
                    let from = foe.position;
                    victim.struck_by(&self.npcs[j], i + 1, &self.npcs[i].traits.wild.species, from, hit.force);
                }
            }
        }
    }

    /// Note dans `memory` qui est mort, et l'état des autres.
    pub fn remember(&self, memory: &mut Memory) {
        for (foe, npc) in self.foes.iter().zip(self.npcs).filter(|(_, n)| !n.returns(memory.staying) && n.pool.is_none()) {
            if foe.left {
                memory.removed.insert(npc.spawn.id);
                memory.people.remove(&npc.spawn.id);
            }
            if foe.absent {
                continue;
            }
            memory.said.extend(foe.said.iter().map(|(class, n)| ((npc.spawn.id, *class), *n)));
            if npc.summoned() {
                // Elle n'existe que dans cette mémoire.
                memory.people.remove(&npc.spawn.id);
                if foe.fighter.alive() {
                    memory.people.insert(npc.spawn.id, Person { health: foe.fighter.health, position: foe.position, facing_left: foe.facing_left, up: false });
                }
                continue;
            }
            if foe.bones.as_ref().is_some_and(|b| !b.spent) {
                // Un squelette reprend sa place, et se relèvera.
                continue;
            }
            if !foe.fighter.alive() {
                memory.removed.insert(npc.spawn.id);
                memory.people.remove(&npc.spawn.id);
                continue;
            }
            let up = foe.angry || foe.body.is_some();
            let health = foe.fighter.health;
            if up || health < foe.fighter.max_health {
                memory.people.insert(npc.spawn.id, Person { health, position: foe.position, facing_left: foe.facing_left, up });
            }
        }
    }

    /// Butin de ceux qui viennent de mourir : leur arme et le tirage de leur fiche.
    pub fn fallen(&mut self) -> Vec<Spill> {
        for i in 0..self.foes.len() {
            let (foe, npc) = (&self.foes[i], &self.npcs[i]);
            if foe.looted || foe.fighter.alive() {
                continue;
            }
            // EventOnDeath attend que toute la troupe soit tombée.
            let last = !self.foes.iter().zip(self.npcs).any(|(f, n)| f.fighter.alive() && n.spawn.class == npc.spawn.class);
            let events = npc.part.death.iter().chain(npc.part.last_death.as_ref().filter(|_| last));
            self.dirges.extend(events.map(|e| (npc.spawn.id, e.clone())));
        }
        let puffs = &mut self.puffs;
        let fresh = self.foes.iter_mut().zip(self.npcs).filter(|(f, _)| !f.fighter.alive() && !f.looted);
        fresh.map(|(foe, npc)| {
            foe.looted = true;
            if let Some(cloud) = foe.beast.as_ref().and_then(Beast::bursts).or(npc.traits.fades.then_some("dust-spawn")) {
                puffs.push((cloud, foe.position));
                foe.fighter.retire();
            }
            let weapon = Some(foe.gear.classfile.clone()).filter(|c| !c.is_empty() && !npc.traits.keeps_weapon);
            // CFunc.Die : ce que lâche un géant tombe de plus bas, celui de Poséidon à ses pieds.
            let low = match npc.look.kind {
                Nature::Giant if npc.spawn.class.ends_with("\\poseidon") => 0.5,
                Nature::Giant => 0.25,
                _ => 0.0,
            };
            Spill { at: (foe.position.0, foe.position.1 + low * npc.spawn.size.1), always: weapon.into_iter().chain(npc.traits.drops.clone()).collect(), ..npc.spill() }
        }).collect()
    }

    /// L'histoire a changé : qui arrive, qui part, qui devient vulnérable ou hostile. `holds` : la condition
    /// est-elle vraie pour ce personnage ?
    /// `place` : où est ce que désigne un nom.
    pub fn heed(&mut self, holds: impl Fn(i32, &str) -> bool, place: impl Fn(&str) -> Option<Vec2>) {
        for (i, npc) in self.npcs.iter().enumerate().filter(|(_, n)| !n.summoned()) {
            let (part, holds) = (&npc.part, |c: &str| holds(npc.spawn.id, c));
            let here = part.presence.open(holds);
            let foe = &mut self.foes[i];
            if foe.absent && here && !foe.left && npc.pool.is_none() {
                *foe = Foe { said: std::mem::take(&mut foe.said), ..Foe::new(self.hero, npc, i) };
            } else if !foe.absent && !here && foe.fighter.alive() {
                foe.dismiss();
            }
            foe.tasks = part.errands.iter().enumerate().filter(|(_, e)| e.gate.open(holds)).filter_map(|(i, e)| Some((i, place(&e.goal)?))).collect();
            foe.leash = part.follows.iter().rev().find(|f| f.gate.open(holds)).cloned();
            foe.feuds = part.feuds.iter().enumerate().filter(|(_, f)| f.gate.open(holds)).map(|(i, _)| i).collect();
            foe.crimes = part.crimes.iter().enumerate().filter(|(_, c)| c.gate.open(holds)).map(|(i, _)| i).collect();
            foe.tongue.lines = part.lines.iter().enumerate().filter(|(_, l)| l.gate.open(holds)).map(|(i, _)| i).collect();
            foe.tongue.gazes = part.gazes.iter().enumerate().filter(|(_, g)| g.gate.open(holds)).map(|(i, _)| i).collect();
            let waits = |c: &Option<String>| c.as_deref().is_some_and(|c| !holds(c));
            foe.traits.untouchable = npc.traits.untouchable || waits(&part.untouchable);
            foe.traits.no_death = npc.traits.no_death || waits(&part.no_death);
            foe.hidden = waits(&part.hidden);
            foe.spared = waits(&part.spared);
            if let Some(beast) = &mut foe.beast {
                beast.keen = part.fights.iter().any(|f| f.keen && f.gate.open(holds));
            }
            let fights = part.fights.iter().filter(|f| f.gate.open(holds)).map(|f| f.within);
            foe.traits.attacks_within = fights.chain(npc.traits.attacks_within).reduce(f32::max);
            foe.idle = !part.fights.is_empty() && foe.traits.attacks_within.is_none();
            if foe.fighter.health <= 0.0 && foe.fighter.alive() && !foe.traits.no_death {
                foe.kill(npc);
            }
        }
    }

    /// Ceux que désigne un événement, par étiquette ou par identifiant.
    fn named(&self, name: &str) -> Option<usize> {
        let id = name.parse().ok();
        self.npcs.iter().position(|n| n.spawn.tag.as_deref() == Some(name) || (n.spawn.id > 0 && Some(n.spawn.id) == id))
    }

    /// Les sentinelles suivent le mobile qui les porte.
    pub fn carry(&mut self, moved: &[(i32, Vec2, f32)]) {
        for (id, at, turned) in moved {
            let Some(i) = self.npcs.iter().position(|n| n.spawn.id == *id) else { continue };
            let foe = &mut self.foes[i];
            if let Some(turret) = foe.turret.as_mut().filter(|_| foe.fighter.alive()) {
                turret.turn(self.npcs[i].spawn.rotation + turned);
                foe.position = *at;
                foe.body.iter_mut().for_each(|b| b.position = *at);
            }
        }
    }

    /// Ceux qui se trouvent là reposent désormais sur le sol, et le suivent.
    pub fn settle(&mut self, at: Vec2, half: Vec2) {
        for (foe, npc) in self.foes.iter_mut().zip(self.npcs) {
            if (foe.position.0 - at.0).abs() < half.0 && (foe.position.1 - at.1).abs() < half.1 && foe.turret.is_none() && foe.fighter.alive() {
                foe.wake(npc);
            }
        }
    }

    /// Tue tous ceux qui portent cette étiquette, ou dont la classe contient ce mot.
    pub fn slay(&mut self, what: &str) {
        for (foe, npc) in self.foes.iter_mut().zip(self.npcs).filter(|(f, n)| f.fighter.alive() && (n.spawn.tag.as_deref() == Some(what) || n.spawn.class.ends_with(what) || n.spawn.class.contains(&format!("-{what}")))) {
            foe.kill(npc);
        }
    }

    /// KillSkeleton : ceux-là tombent en morceaux et ne se relèveront plus. Sans étiquette : tous.
    pub fn crumble(&mut self, tag: Option<&str>) {
        for (foe, npc) in self.foes.iter_mut().zip(self.npcs).filter(|(f, n)| n.traits.reforms.is_some() && !f.absent && tag.is_none_or(|t| n.spawn.tag.as_deref() == Some(t))) {
            if foe.fighter.alive() {
                foe.kill(npc);
            }
            if let Some(death) = &mut foe.fighter.death {
                death.at = foe.fighter.time + 3.0 - BODY_TIME;
            }
            let bones = foe.bones.get_or_insert_with(|| Bones::new(npc.traits.reforms.unwrap_or_default(), false, npc.spawn.id));
            bones.spent = true;
        }
    }

    /// Pieds de ceux qui se tiennent debout.
    pub fn feet(&self) -> Vec<Vec2> {
        self.foes.iter().zip(self.npcs).filter(|(f, _)| f.fighter.alive() && !f.absent && f.grounded()).map(|(f, n)| (f.position.0, f.position.1 + n.spawn.size.1 / 2.0)).collect()
    }

    /// Combien de cette classe sont en vie.
    pub fn count(&self, class: &str) -> usize {
        self.foes.iter().zip(self.npcs).filter(|(f, n)| f.fighter.alive() && n.spawn.class.contains(class)).count()
    }

    pub fn slay_all(&mut self, class: &str) {
        for (foe, npc) in self.foes.iter_mut().zip(self.npcs).filter(|(f, n)| f.fighter.alive() && n.spawn.class.contains(class)) {
            foe.kill(npc);
        }
    }

    /// Tue tous ceux que l'on voit d'ici.
    pub fn slay_near(&mut self, at: Vec2, half: Vec2) {
        for (foe, npc) in self.foes.iter_mut().zip(self.npcs).filter(|(f, _)| f.fighter.alive() && !f.absent) {
            if (foe.position.0 - at.0).abs() < half.0 && (foe.position.1 - at.1).abs() < half.1 {
                foe.kill(npc);
            }
        }
    }

    /// Vitesse à laquelle il se déplace.
    pub fn pace(&self, class: &str) -> f32 {
        self.first(class).and_then(|i| self.foes[i].body.as_ref()).map_or(0.0, |b| b.velocity.0.abs())
    }

    /// Le rôle de cette classe, pour que le joueur le prenne.
    pub fn role(&self, class: &str) -> Option<&'a Npc> {
        self.npcs.iter().find(|n| n.spawn.class.ends_with(class))
    }

    /// Le premier de cette classe qui soit là.
    fn first(&self, class: &str) -> Option<usize> {
        self.foes.iter().zip(self.npcs).position(|(f, n)| n.spawn.class.ends_with(class) && !f.absent)
    }

    /// Où est-il, et sa santé (au plus zéro s'il est mort).
    pub fn vitals(&self, class: &str) -> Option<(Vec2, f32, f32)> {
        self.first(class).map(|i| (self.foes[i].position, self.foes[i].fighter.health, self.foes[i].fighter.max_health))
    }

    /// Ce personnage combat-il le joueur ?
    pub fn fights(&self, class: &str) -> bool {
        self.first(class).is_some_and(|i| self.foes[i].angry && self.foes[i].fighter.alive())
    }

    /// Il change de forme : `from` s'efface, `to` sort de la réserve à sa place, avec sa santé. Rend le lieu.
    pub fn morph(&mut self, from: &str, to: &str) -> Option<Vec2> {
        let i = self.first(from)?;
        let j = self.npcs.iter().zip(&self.foes).position(|(n, f)| n.spawn.class.ends_with(to) && f.absent)?;
        let (at, left, health, most) = (self.foes[i].position, self.foes[i].facing_left, self.foes[i].fighter.health, self.foes[i].fighter.max_health);
        self.foes[i].dismiss();
        self.foes[i].left = true;
        let said = std::mem::take(&mut self.foes[j].said);
        // Les pieds restent au même niveau.
        let drop = (self.npcs[i].spawn.size.1 - self.npcs[j].spawn.size.1) / 2.0;
        self.foes[j] = Foe { position: (at.0, at.1 + drop - 0.1), facing_left: left, stays: true, said, ..Foe::new(self.hero, &self.npcs[j], j) };
        (self.foes[j].fighter.health, self.foes[j].fighter.max_health) = (health, most);
        self.foes[j].wake(&self.npcs[j]);
        Some(at)
    }

    /// Tous ceux de cette classe s'effacent ; d'autres prennent leur place tant que la réserve suffit. Rend les lieux.
    pub fn swap(&mut self, from: &str, to: Option<&str>) -> Vec<Vec2> {
        let mut out = Vec::new();
        while let Some(i) = self.first(from) {
            if self.foes[i].fighter.alive() {
                out.push(self.foes[i].position);
            }
            if to.and_then(|to| self.morph(from, to)).is_none() {
                self.foes[i].dismiss();
            }
        }
        out
    }

    /// Il reparaît ailleurs, sans qu'on l'ait vu marcher.
    pub fn relocate(&mut self, class: &str, at: Vec2) {
        if let Some(i) = self.first(class) {
            let foe = &mut self.foes[i];
            foe.position = at;
            foe.body.iter_mut().for_each(|b| (b.position, b.velocity) = (at, (0.0, 0.0)));
        }
    }

    /// Il court à cette vitesse, et non à celle de sa fiche.
    pub fn haste(&mut self, class: &str, speed: Option<f32>) {
        if let Some(i) = self.first(class) {
            self.foes[i].haste = speed;
        }
    }

    /// Une bête court là (GoToOverride), à cette allure.
    pub fn lure(&mut self, class: &str, at: Option<Vec2>, pace: f32) {
        if let Some(beast) = self.first(class).and_then(|i| self.foes[i].beast.as_mut()) {
            (beast.goal, beast.gait, beast.led) = (at, Some(pace), true);
        }
    }

    /// Où s'assied le cavalier de `i`.
    fn saddle(&self, i: usize) -> (Vec2, bool) {
        let (foe, npc) = (&self.foes[i], &self.npcs[i]);
        let seat = if npc.look.kind == Nature::Hippocamp { "tail01" } else { "bicep" };
        let back = foe.limbs(npc, self.hero).iter().find(|l| l.name == seat).map_or(foe.position, |l| l.center);
        let drift = foe.body.as_ref().map_or((0.0, 0.0), |b| b.velocity);
        let way = if foe.facing_left { 2.5 } else { -2.5 };
        ((back.0 + way + drift.0 * STEP, back.1 - 0.75 + drift.1 * STEP), foe.facing_left)
    }

    /// `rider` enfourche la monture libre la plus proche de cette classe.
    pub fn ride(&mut self, rider: &str, horse: &str) {
        let Some(i) = self.first(rider).filter(|i| self.foes[*i].mount.is_none()) else { return };
        let at = self.foes[i].position;
        let free = |j: &usize| self.npcs[*j].spawn.class.ends_with(horse) && self.foes[*j].fighter.alive() && !self.foes.iter().any(|f| f.mount == Some(*j));
        self.foes[i].mount = (0..self.foes.len()).filter(free).min_by(|a, b| distance(self.foes[*a].position, at).total_cmp(&distance(self.foes[*b].position, at)));
    }

    /// Chaque cavalier de cette classe enfourche la monture libre qui se trouve sous lui.
    pub fn saddle_up(&mut self, rider: &str, horse: &str) {
        for i in 0..self.foes.len() {
            let foe = &self.foes[i];
            if !self.npcs[i].spawn.class.ends_with(rider) || foe.mount.is_some() || foe.up || !foe.fighter.alive() {
                continue;
            }
            let at = foe.position;
            let free = |j: &usize| {
                let horse = self.npcs[*j].spawn.class.ends_with(horse) && self.foes[*j].fighter.alive() && !self.foes[*j].absent;
                horse && distance(self.foes[*j].position, at) < 8.0 && !self.foes.iter().any(|f| f.mount == Some(*j))
            };
            self.foes[i].mount = (0..self.foes.len()).find(free);
        }
    }

    /// Ces cavaliers chargent, dépassent leur cible et font demi-tour plus loin.
    pub fn joust(&mut self, rider: &str, hero: Vec2, pace: f32) {
        for i in 0..self.foes.len() {
            if !self.npcs[i].spawn.class.ends_with(rider) || !self.foes[i].fighter.alive() {
                continue;
            }
            let Some(horse) = self.foes[i].mount.map(|j| &mut self.foes[j]) else { continue };
            let dx = hero.0 - horse.position.0;
            let speed = horse.body.as_ref().map_or(0.0, |b| b.velocity.0);
            // Arrêté, par un mur peut-être, il revient vers sa cible.
            let way = if dx.abs() > 30.0 || speed.abs() < 0.5 { dx.signum() } else { speed.signum() };
            let near = dx.abs() < 150.0;
            if let Some(beast) = horse.beast.as_mut() {
                let goal = (hero.0 + way * 40.0, hero.1);
                // Le but ne change que s'il est presque atteint.
                let old = beast.goal.filter(|g| speed.abs() >= 0.5 && (g.0 - horse.position.0).abs() > 12.0);
                (beast.goal, beast.gait, beast.led) = (near.then(|| old.unwrap_or(goal)), Some(pace), true);
            }
        }
    }

    /// La monture de ce cavalier court vers `to`.
    pub fn spur(&mut self, rider: &str, to: Vec2, pace: f32) -> bool {
        let Some(j) = self.first(rider).and_then(|i| self.foes[i].mount) else { return false };
        if let Some(beast) = self.foes[j].beast.as_mut() {
            (beast.goal, beast.gait, beast.led) = (Some(to), Some(pace), true);
        }
        true
    }

    /// Il vole vers ce point (PotionType.FLY) ; None : il se pose.
    pub fn soar(&mut self, class: &str, to: Option<(Vec2, f32)>) {
        if let Some(i) = self.first(class) {
            self.foes[i].wings = to;
        }
    }

    /// CurrentCodeSetPotions = FULLSHIELD.
    pub fn ward(&mut self, class: &str, on: bool) {
        if let Some(i) = self.first(class) {
            self.foes[i].fighter.warded = on;
        }
    }

    /// Une arme capable de percer cette protection vient-elle de le toucher ? La réponse ne se donne qu'une fois.
    pub fn pricked(&mut self, class: &str) -> bool {
        self.first(class).is_some_and(|i| std::mem::take(&mut self.foes[i].fighter.pricked))
    }

    /// Ce geste de corps entier l'occupe-t-il encore ?
    pub fn posing(&self, class: &str) -> bool {
        self.first(class).is_some_and(|i| self.foes[i].pose.is_some_and(|p| p.1 > self.foes[i].fighter.time))
    }

    /// Secondes depuis le dernier coup qui l'a blessé.
    pub fn hit_since(&self, class: &str) -> f32 {
        self.first(class).map_or(f32::MAX, |i| self.foes[i].fighter.time - self.foes[i].fighter.last_hit)
    }

    /// Où est sa tête.
    pub fn head(&self, class: &str) -> Option<Vec2> {
        let i = self.first(class)?;
        self.foes[i].limbs(&self.npcs[i], self.hero).iter().find(|l| l.name == "head").map(|l| l.center)
    }

    /// Le pousse de côté.
    pub fn nudge(&mut self, class: &str, x: f32) {
        if let Some(i) = self.first(class) {
            self.foes[i].position.0 += x;
            self.foes[i].body.iter_mut().for_each(|b| b.position.0 += x);
        }
    }

    /// Le tourne.
    pub fn look(&mut self, who: i32, left: bool) {
        self.foes.iter_mut().zip(self.npcs).filter(|(_, n)| n.spawn.id == who).for_each(|(f, _)| f.facing_left = left);
    }

    /// Sa gorge, pour ce qu'il dit.
    pub fn throat(&self, who: i32) -> Option<u32> {
        self.npcs.iter().position(|n| n.spawn.id == who).map(|i| self.foes[i].fighter.throat)
    }

    /// Il garde cette posture si longtemps.
    pub fn hold_pose(&mut self, who: i32, name: &str, seconds: f32) {
        for (foe, npc) in self.foes.iter_mut().zip(self.npcs).filter(|(_, n)| n.spawn.id == who) {
            foe.pose = self.hero.moves_of(npc).find(name).map(|p| (p, foe.fighter.time + seconds));
        }
    }

    /// Il s'élance à cette vitesse.
    pub fn fling(&mut self, class: &str, velocity: Vec2) {
        if let Some(body) = self.first(class).and_then(|i| self.foes[i].body.as_mut()) {
            body.velocity = velocity;
        }
    }

    /// Une explosion qu'il déclenche.
    pub fn burst(&mut self, class: &str, blast: Explosion, at: Vec2, effect: &str) {
        if let Some(i) = self.first(class) {
            self.quakes.push((blast, at, Owner::Foe(i), effect.to_string()));
        }
    }

    /// Ceux de cette classe qui vivent, et où.
    pub fn standing(&self, class: &str) -> Vec<(usize, Vec2)> {
        let here = |(f, n): &(&Foe, &Npc)| !f.absent && f.fighter.alive() && n.spawn.class.contains(class);
        self.foes.iter().zip(self.npcs).enumerate().filter(|(_, x)| here(x)).map(|(i, (f, _))| (i, f.position)).collect()
    }

    /// Ceux qui sont tombés dans le vide.
    pub fn lose(&mut self, falls: impl Fn(Vec2) -> bool) {
        for (foe, npc) in self.foes.iter_mut().zip(self.npcs).filter(|(f, _)| f.body.is_some() && f.fighter.alive() && !f.absent && falls(f.position)) {
            foe.kill(npc);
        }
    }

    /// Il y a combien de temps on l'a blessé.
    pub fn since_hit(&self, class: &str) -> f32 {
        self.first(class).map_or(f32::MAX, |i| self.foes[i].fighter.time - self.foes[i].fighter.last_hit)
    }

    pub fn mend(&mut self, class: &str, points: f32) {
        if let Some(i) = self.first(class) {
            let fighter = &mut self.foes[i].fighter;
            fighter.health = (fighter.health + points).min(fighter.max_health);
            fighter.shown = 2.0;
        }
    }

    /// Ceux-là s'en vont pour de bon.
    pub fn exile(&mut self, class: &str, to: Vec2) {
        for (foe, _) in self.foes.iter_mut().zip(self.npcs).filter(|(f, n)| n.spawn.class.contains(class) && f.fighter.alive() && !f.absent) {
            foe.exile = Some(to);
        }
    }

    /// Il arme un tir ou un coup.
    pub fn charging(&self, class: &str) -> bool {
        self.first(class).is_some_and(|i| self.foes[i].fighter.charge > 0.0)
    }

    /// Identifiant du premier de cette classe.
    pub fn whose(&self, class: &str) -> Option<i32> {
        self.first(class).map(|i| self.npcs[i].spawn.id)
    }

    /// Tire de la réserve quelqu'un de cette classe.
    pub fn summon(&mut self, class: &str, at: Vec2) -> bool {
        let Some(i) = self.npcs.iter().zip(&self.foes).position(|(n, f)| (f.absent || (f.gone() && n.spawn.class == WATCHMAN)) && n.pool.is_some() && n.spawn.class == class) else { return false };
        self.foes[i] = Foe { position: at, stays: true, ..Foe::new(self.hero, &self.npcs[i], i) };
        self.foes[i].wake(&self.npcs[i]);
        true
    }

    /// Ceux de cette classe qui sont là, morts depuis moins de `seconds` compris ; et si le joueur a tué l'un de ces morts.
    pub fn roll_call(&self, class: &str, seconds: f32) -> (usize, bool) {
        let fresh = |f: &&Foe| f.fighter.death.as_ref().is_none_or(|d| f.fighter.time - d.at < seconds);
        let here = || self.foes.iter().zip(self.npcs).filter(|(f, n)| !f.absent && n.spawn.class.contains(class)).map(|(f, _)| f).filter(fresh);
        (here().count(), here().any(|f| f.prize && !f.fighter.alive()))
    }

    /// Les statues s'éveillent quand on approche, si l'histoire le veut. Vrai si l'une d'elles vient de le faire.
    pub fn stir(&mut self, hero: Vec2, holds: impl Fn(&str) -> bool) -> bool {
        let fighting = !self.calm(hero);
        let mut any = false;
        for (foe, npc) in self.foes.iter_mut().zip(self.npcs).filter(|(f, _)| f.stone.is_some() && !f.absent) {
            let own = npc.spawn.own.as_str();
            if distance(foe.position, hero) < 20.0 && (own.is_empty() || holds(own) || (own == "hostile" && fighting)) {
                (foe.stone, foe.up) = (None, true);
                noise::cue("FX_Statue_Wake", foe.position);
                any = true;
            }
        }
        any
    }

    /// ApolloPowersUpdate : la lumière du Soleil, ou un Asclépien, rend les gardes invulnérables. Rend les liens à montrer.
    pub fn sunlight(&mut self, lamps: &[Vec2], solids: &[Solid]) -> Vec<(Vec2, Vec2)> {
        let healers = self.foes.iter().zip(self.npcs).filter(|(f, n)| f.fighter.alive() && !f.absent && n.look.name == "Asclepian").map(|(f, _)| f.position);
        let sources: Vec<Vec2> = lamps.iter().copied().chain(healers).collect();
        let mut links = Vec::new();
        for (foe, _) in self.foes.iter_mut().zip(self.npcs).filter(|(f, n)| n.traits.sunlit && f.fighter.alive() && !f.absent) {
            let lit = sources.iter().filter(|s| distance(**s, foe.position) < 27.0 && clear(solids, foe.position, **s));
            let before = links.len();
            links.extend(lit.map(|s| (foe.position, *s)));
            foe.fighter.warded = links.len() > before;
        }
        links
    }

    /// Arme de réserve numéro `n`, et la colère qui va avec.
    pub fn arm(&mut self, class: &str, n: Option<usize>) {
        if let Some(i) = self.first(class) {
            self.foes[i].angry = true;
            if let Some(gear) = n.and_then(|n| self.npcs[i].spares.get(n)) {
                self.foes[i].gear = gear.clone();
            }
        }
    }

    /// De cette liste, ceux que la barque a dépassés d'au moins vingt unités et qui attendaient cela.
    pub fn astern(&self, x: f32) -> Vec<i32> {
        let waits = |(f, n): &(&Foe, &Npc)| x > f.position.0 + 20.0 && n.part.fights.iter().any(|f| f.gate.when.as_deref().is_some_and(|w| w.ends_with("astern")));
        self.foes.iter().zip(self.npcs).filter(waits).map(|(_, n)| n.spawn.id).collect()
    }

    /// Ce personnage est mort.
    pub fn fell(&self, name: &str) -> bool {
        self.named(name).is_some_and(|i| !self.foes[i].fighter.alive())
    }

    /// Remove et Disable : il s'en va, sans mourir.
    pub fn remove(&mut self, name: &str) {
        if let Some(i) = self.named(name) {
            self.foes[i].dismiss();
            self.foes[i].left = true;
        }
    }

    pub fn kill(&mut self, name: &str) {
        if let Some(i) = self.named(name).filter(|&i| self.foes[i].fighter.alive()) {
            self.foes[i].kill(&self.npcs[i]);
        }
    }

    /// RemoveOtherClassCharacters.
    pub fn alone(&mut self, id: i32) {
        let Some(class) = self.npcs.iter().find(|n| n.spawn.id == id).map(|n| &n.spawn.class) else { return };
        for (foe, _) in self.foes.iter_mut().zip(self.npcs).filter(|(_, n)| n.spawn.id != id && n.spawn.class == *class) {
            foe.dismiss();
            foe.left = true;
        }
    }

    /// Zone ISATTACKER : ceux qui voient le joueur le tiennent pour un ennemi.
    pub fn provoke(&mut self, player: Vec2, solids: &[Solid]) {
        let team = self.hero.traits().team;
        for (foe, npc) in self.foes.iter_mut().zip(self.npcs).filter(|(f, n)| f.fighter.alive() && n.traits.team != team) {
            if !foe.angry && distance(foe.position, player) < LOST && clear(solids, foe.position, player) {
                foe.struck(npc, (0.0, 0.0));
            }
        }
    }

    /// Le dialogue que `i` tiendrait au joueur : le dernier possible de sa fiche (CanUseDialog).
    fn talk(&self, i: usize, calm: bool, holds: &impl Fn(i32, &str) -> bool) -> Option<&'a Talk> {
        let (foe, npc) = (&self.foes[i], &self.npcs[i]);
        if npc.part.talks.is_empty() || !foe.fighter.alive() || foe.leaves.is_some() {
            return None;
        }
        let fit = (foe.fighter.health / foe.fighter.max_health).max(0.0);
        if foe.scared.is_some() {
            return None;
        }
        let mood = |m: &String| if foe.errand.is_some() {
            m == "GOTO"
        } else if foe.angry || foe.prey.is_some() {
            ["COMBAT", "FINDENEMY"].contains(&m.as_str())
        } else {
            *m == foe.mood || ["STATIONARY", "WANDER", "FOLLOW", "RETURN", "DANCING"].contains(&m.as_str())
        };
        npc.part.talks.iter().rev().find(|t| {
            let times = foe.said.get(&t.class).copied().unwrap_or(0);
            (t.most == 0 || times < t.most)
                && (calm || t.in_combat)
                && (!t.sells || self.sells(i) || !npc.look.gifts.is_empty())
                && (t.moods.is_empty() || t.moods.iter().any(mood))
                && (t.health.0..=t.health.1).contains(&fit)
                && t.gate.open(|c| holds(npc.spawn.id, c))
                && self.purse >= t.coins
                && !(t.fine && (self.trespass || self.amnesty || !foe.angry))
        })
    }

    /// Celui qui s'adresse de lui-même au joueur : identifiant, nom et dialogue.
    pub fn hails(&mut self, player: Vec2, solids: &[Solid], holds: impl Fn(i32, &str) -> bool) -> Option<(i32, &'a str, &'a Talk)> {
        let calm = self.calm(player);
        for i in 0..self.foes.len() {
            let Some(talk) = self.talk(i, calm, &holds) else { continue };
            let foe = &self.foes[i];
            let first = !foe.said.contains_key(&talk.class);
            if first && talk.forced.is_some_and(|d| distance(foe.position, player) < d) && (talk.overheard || self.npcs[i].part.keen || foe.leash.as_ref().is_some_and(|f| f.keen) || clear(solids, foe.position, player)) {
                return Some(self.speak(i, talk));
            }
        }
        None
    }

    fn speak(&mut self, i: usize, talk: &'a Talk) -> (i32, &'a str, &'a Talk) {
        *self.foes[i].said.entry(talk.class).or_default() += 1;
        (self.npcs[i].spawn.id, self.npcs[i].look.name.as_str(), talk)
    }

    /// Celui qui parle fait ce geste, tourné vers `toward` ; None : il a fini.
    pub fn gesture(&mut self, who: i32, gesture: Option<&str>, toward: Option<Vec2>) {
        let Some(i) = self.npcs.iter().position(|n| n.spawn.id == who) else { return };
        let (foe, moves) = (&mut self.foes[i], self.hero.moves_of(&self.npcs[i]));
        let acted = foe.acting.take().is_some();
        foe.fighter.speech = None;
        if let Some(name) = gesture {
            let found = moves.find(name);
            // Un geste complet demande un corps libre, debout.
            let whole = !name.contains("torso");
            let seated = matches!(self.npcs[i].spawn.state.as_str(), "ONCHAIR" | "SITTING" | "DEAD" | "GROUND");
            if !whole {
                foe.fighter.speech = found;
            } else if !seated {
                foe.acting = found;
            }
        }
        if let Some(rest) = self.npcs[i].rest().iter().find_map(|n| moves.find(n)).filter(|_| acted && foe.acting.is_none()) {
            foe.animation.transition_to(rest, 0.3);
        }
        if let Some(at) = toward.filter(|at| (at.0 - foe.position.0).abs() > 1.0 && foe.turret.is_none() && foe.beast.is_none()) {
            foe.facing_left = at.0 < foe.position.0;
        }
    }

    /// SetCustomAnimation ; rend l'instant où le geste fait paraître une divinité (« divine-explode »), et le lieu.
    pub fn strike_pose(&mut self, who: i32, name: &str) -> Option<(f32, Vec2)> {
        let i = self.npcs.iter().position(|n| n.spawn.id == who)?;
        let moves = self.hero.moves_of(&self.npcs[i]);
        let pose = moves.find(name)?;
        let foe = &mut self.foes[i];
        foe.pose = Some((pose, foe.fighter.time + moves.anims[pose].duration()));
        foe.up = true;
        let key = moves.anims[pose].keyframes.iter().find(|k| k.trigger == "divine-explode")?;
        Some((key.frame as f32 / moves.anims[pose].frame_rate.max(1) as f32, foe.position))
    }

    pub fn length(&self, who: i32, name: &str) -> f32 {
        self.npcs.iter().find(|n| n.spawn.id == who).map_or(0.0, |n| self.hero.moves_of(n).duration(name))
    }

    /// Identifiant de celui que désigne une étiquette.
    pub fn called(&self, name: &str) -> Option<i32> {
        self.named(name).map(|i| self.npcs[i].spawn.id)
    }

    /// Rang, centre et haut (unités) d'un personnage en vie.
    pub fn face(&self, who: i32) -> Option<(usize, Vec2, f32)> {
        let i = self.npcs.iter().position(|n| n.spawn.id == who)?;
        let foe = &self.foes[i];
        let up = if matches!(self.npcs[i].spawn.state.as_str(), "ONCHAIR" | "SITTING") { 0.25 } else { 0.5 };
        foe.fighter.alive().then(|| (i, foe.position, foe.position.1 - self.npcs[i].spawn.size.1 * up))
    }

    /// Ce marchand-là se présente-t-il sous ce rang ?
    pub fn sells(&self, i: usize) -> bool {
        self.npcs.get(i).is_some_and(|n| !n.look.sells.is_empty() || n.look.teaches.is_some())
    }

    /// Celui à qui l'on peut parler : son rang et le point au-dessus de lui (pixels).
    pub fn talker(&self, player: Vec2, holds: impl Fn(i32, &str) -> bool) -> Option<(usize, (f32, f32))> {
        let near = |f: &Foe| (f.position.0 - player.0).abs() < 6.0 && (f.position.1 - player.1).abs() < 4.0;
        let calm = self.calm(player);
        let i = (0..self.foes.len()).find(|&i| near(&self.foes[i]) && self.talk(i, calm, &holds).is_some())?;
        let (x, y) = self.foes[i].position;
        Some((i, (x * UNIT, (y - self.npcs[i].spawn.size.1 / 2.0) * UNIT)))
    }

    pub fn address(&mut self, i: usize, player: Vec2, holds: impl Fn(i32, &str) -> bool) -> Option<(i32, &'a str, &'a Talk)> {
        let talk = self.talk(i, self.calm(player), &holds)?;
        Some(self.speak(i, talk))
    }

    /// Le marchand à portée de voix : son rang et le point au-dessus de lui (pixels).
    pub fn merchant(&self, player: Vec2) -> Option<(usize, (f32, f32))> {
        let near = self.foes.iter().zip(self.npcs).position(|(f, n)| {
            (!n.look.sells.is_empty() || n.look.teaches.is_some()) && !f.angry && f.fighter.alive() && (f.position.0 - player.0).abs() < 6.0 && (f.position.1 - player.1).abs() < 4.0
        })?;
        let (x, y) = self.foes[near].position;
        Some((near, (x * UNIT, (y - self.npcs[near].spawn.size.1 / 2.0) * UNIT)))
    }

    /// NoAttackers : on ne commerce pas en plein combat.
    pub fn calm(&self, player: Vec2) -> bool {
        !self.foes.iter().any(|f| f.angry && f.fighter.alive() && (f.position.0 - player.0).hypot(f.position.1 - player.1) < LOST)
    }

    /// CombatAttackers : s'en prend-on au joueur, et l'un d'eux le voit-il ? Puis : se bat-on tout près, avec qui que ce soit ?
    pub fn battle(&self, player: Vec2, solids: &[Solid]) -> (bool, bool, bool) {
        let living = || self.foes.iter().zip(self.npcs).filter(|(f, _)| f.fighter.alive() && !f.absent && !f.hidden);
        let hunters = || living().filter(|(f, _)| f.angry && distance(f.position, player) < LOST);
        let close = |p: Vec2| (p.0 - player.0).abs() < 35.0 && (p.1 - player.1).abs() < 20.0;
        let fights = |f: &Foe| f.angry || f.prey.is_some() || f.beast.as_ref().is_some_and(Beast::hunting);
        let brawl = living().any(|(f, n)| !n.summoned() && !n.traits.hushed && close(f.position) && fights(f));
        (hunters().next().is_some(), hunters().any(|(f, _)| clear(solids, f.position, player)), brawl)
    }

    /// Reste-t-il quelqu'un à cette hauteur ?
    pub fn level_with(&self, y: f32) -> bool {
        self.foes.iter().any(|f| f.fighter.alive() && !f.absent && (f.position.1 - y).abs() < 20.0)
    }

    /// Une sentinelle ennemie tient-elle le joueur en joue ?
    pub fn watched(&self) -> bool {
        self.foes.iter().zip(self.npcs).any(|(f, n)| !n.summoned() && f.fighter.alive() && f.turret.as_ref().is_some_and(|t| t.target().is_some()))
    }

    /// Traits lâchés pendant ce pas.
    pub fn launches(&mut self) -> Vec<Launch> {
        let mut out = Vec::new();
        for (i, (foe, npc)) in self.foes.iter_mut().zip(self.npcs).enumerate() {
            let Some(charge) = foe.fighter.loosed.take() else { continue };
            let Some((ammo, image)) = foe.gear.missile.clone() else { continue };
            let limbs = foe.limbs(npc, self.hero);
            if let Some(target) = foe.turret.as_ref().and_then(Turret::target) {
                // Le trait part du canon, droit sur la cible ; plusieurs, en éventail.
                let from = limbs.iter().find(|l| l.name == "barrel").map_or(foe.position, |l| l.center);
                let angle = (target.1 - from.1).atan2(target.0 - from.0);
                for n in 0..ammo.number.max(1) {
                    let (s, c) = (angle + (n as f32 - (ammo.number.max(1) - 1) as f32 / 2.0) * 0.1).sin_cos();
                    out.push(Launch { owner: Owner::Foe(i), ammo: ammo.clone(), image, color: npc.color(), from, center: foe.position, velocity: (c * ammo.speed * charge, s * ammo.speed * charge), ware: None });
                }
                continue;
            }
            let from = limbs.iter().find(|l| l.name == "weapon").map_or(foe.position, |l| l.center);
            // En vol, il vise du bout de son arc ; les autres, de l'épaule.
            let mark = foe.mark.filter(|_| foe.wings.is_some());
            let angle = mark.map_or(foe.fighter.angle(), |to| ammo.aim(from, to));
            let way = if mark.map_or(foe.facing_left, |to| to.0 < from.0) { -1.0 } else { 1.0 };
            let count = ammo.number.max(1);
            for n in 0..count {
                let (s, c) = (angle + (n as f32 - (count - 1) as f32 / 2.0) * 0.1).sin_cos();
                let velocity = (way * c * ammo.speed * charge, -s * ammo.speed * charge);
                out.push(Launch { owner: Owner::Foe(i), ammo: ammo.clone(), image, color: npc.color(), from, center: foe.position, velocity, ware: None });
            }
        }
        out
    }

    /// Centre d'un personnage, tant que son corps est là.
    pub fn center(&self, who: usize) -> Option<Vec2> {
        self.foes.get(who).filter(|f| !f.gone()).map(|f| f.position)
    }

    /// Celui-ci est-il du côté du joueur ?
    pub fn friendly(&self, owner: Owner) -> bool {
        self.team_of(owner) == Some(self.hero.traits().team)
    }

    /// Un trait lancé par `owner` contre ceux des autres camps, de `from` à `to`, avant la fraction `limit` du trajet :
    /// qui est touché, où, avec quel effet, et son centre.
    pub fn shot(&mut self, from: Vec2, to: Vec2, limit: f32, harm: f32, ammo: &Ammo, owner: Owner) -> Option<(usize, f32, Outcome, Vec2)> {
        let team = self.team_of(owner);
        let mut best: Option<(usize, f32, bool)> = None;
        for (i, (foe, npc)) in self.foes.iter().zip(self.npcs).enumerate() {
            let near = (foe.position.0 - from.0).abs() < 15.0 && (foe.position.1 - from.1).abs() < 15.0;
            if !near || !foe.fighter.alive() || Some(npc.traits.team) == team || owner == Owner::Foe(i) || (owner == Owner::Player && Some(i) == self.steed) || foe.spared || foe.stone.is_some() || foe.traits.untouchable {
                continue;
            }
            let limbs = foe.limbs(npc, self.hero);
            if let Some((t, limb)) = combat::pierced(&limbs, from, to).filter(|(t, _)| *t <= best.map_or(limit, |b| b.1)) {
                best = Some((i, t, limb.name == "head"));
            }
        }
        let (i, t, head) = best?;
        let archer = match owner {
            Owner::Foe(k) => Some((k, self.npcs[k].traits.wild.species.clone(), self.foes[k].position, self.foes[k].prey)),
            _ => None,
        };
        let rule = archer.as_ref().and_then(|a| a.3.filter(|p| p.0 == i).map(|p| self.npcs[a.0].part.feuds[p.1].harm));
        let harm = harm * rule.unwrap_or(1.0);
        let (foe, npc) = (&mut self.foes[i], &self.npcs[i]);
        let blow = ammo.blow(harm, from, to, t, head);
        let before = foe.fighter.health;
        let outcome = combat::land(foe.target(i), &blow);
        if owner == Owner::Player {
            foe.drum(before, outcome);
        }
        foe.prize |= matches!(outcome, Outcome::Hurt | Outcome::Killed) && owner == Owner::Player;
        let force = (blow.way.0 * 2000.0, 0.0);
        match archer {
            Some((k, species, at, _)) => foe.struck_by(npc, k + 1, &species, at, force),
            None => foe.struck(npc, force),
        }
        Some((i, t, outcome, foe.position))
    }

    /// Équipe du poseur ; celle de personne pour un piège du niveau.
    fn team_of(&self, owner: Owner) -> Option<i32> {
        match owner {
            Owner::Player => Some(self.hero.traits().team),
            Owner::Foe(i) => Some(self.npcs[i].traits.team),
            Owner::Level => None,
        }
    }

    /// Quelqu'un se tient-il sur le sol à moins de `range` ?
    pub fn near(&self, at: Vec2, range: f32, owner: Owner) -> bool {
        let team = self.team_of(owner);
        self.foes.iter().zip(self.npcs).any(|(f, n)| {
            f.fighter.alive() && Some(n.traits.team) != team && !f.traits.untouchable && f.grounded() && (f.position.0 - at.0).hypot(f.position.1 - at.1) < range
        })
    }

    /// Des mâchoires se ferment sur le premier qui marche dessus : son rang et son centre.
    pub fn snap(&mut self, at: Vec2, half: f32, owner: Owner, blow: &Blow) -> Option<(usize, Vec2)> {
        let team = self.team_of(owner);
        let caught = |(f, n): (&Foe, &Npc)| {
            f.fighter.alive() && Some(n.traits.team) != team && !f.traits.untouchable && combat::treads(f.position, n.spawn.size, at, half)
        };
        let i = self.foes.iter().zip(self.npcs).position(caught)?;
        let (foe, npc) = (&mut self.foes[i], &self.npcs[i]);
        foe.fighter.snare(SNARE_TIME);
        combat::land(Target { guard: None, ..foe.target(i) }, blow);
        foe.struck(npc, (0.0, 0.0));
        Some((i, foe.position))
    }

    /// Ceux que touche une pique ou une lame, parmi ceux que `rested` laisse prendre.
    pub fn mauled(&mut self, zone: &Polygon, from: Vec2, reach: f32, blow: impl Fn(Vec2, Vec2) -> Blow, leap: Option<Vec2>, rested: impl Fn(usize) -> bool) -> Vec<usize> {
        let mut hit = Vec::new();
        for (i, (foe, npc)) in self.foes.iter_mut().zip(self.npcs).enumerate() {
            let (at, (w, h)) = (foe.position, npc.spawn.size);
            let near = (at.0 - from.0).hypot(at.1 - from.1) < reach + h;
            if !near || !foe.fighter.alive() || npc.traits.nimble || foe.traits.untouchable || !rested(i) {
                continue;
            }
            let body = Polygon::rectangle(at, (w * 0.6, h), 0.0).filter(|b| leap.is_some() && b.overlaps(zone)).map(|_| at);
            let Some(point) = body.or_else(|| combat::grazed(&foe.limbs(npc, self.hero), zone, from).filter(|_| leap.is_none()).map(|g| g.0)) else { continue };
            combat::land(foe.target(i), &blow(point, at));
            if foe.turret.is_none() {
                foe.wake(npc);
            }
            if let (Some(body), Some((x, y))) = (&mut foe.body, leap) {
                body.velocity = (if x.abs() > 1.0 { x } else { body.velocity.0 }, if y.abs() > 1.0 { y } else { body.velocity.1 });
            }
            hit.push(i);
        }
        hit
    }

    /// Centres de ceux qui brûlent, et secondes de flammes qui leur restent.
    pub fn burning(&self) -> impl Iterator<Item = (Vec2, f32)> + '_ {
        self.foes.iter().filter(|f| !f.gone()).filter_map(|f| Some((f.position, f.fighter.burning()?)))
    }

    /// Une explosion : elle n'épargne que les compagnons de celui qui l'a lancée.
    pub fn blast(&mut self, blast: Explosion, at: Vec2, owner: Owner, solids: &[Solid], direct: Option<usize>) {
        let team = self.team_of(owner);
        for foe in self.foes.iter_mut().filter(|f| distance(f.position, at) < BANG && clear(solids, f.position, at)) {
            foe.beast.iter_mut().for_each(Beast::startle);
        }
        for (i, (foe, npc)) in self.foes.iter_mut().zip(self.npcs).enumerate() {
            if !foe.fighter.alive() || Some(npc.traits.team) == team || foe.stone.is_some() || foe.traits.untouchable {
                continue;
            }
            if let Some((blow, force)) = combat::blown(blast, at, foe.position, solids, direct == Some(i)) {
                let before = foe.fighter.health;
                let outcome = combat::land(foe.target(i), &blow);
                if owner == Owner::Player {
                    foe.drum(before, outcome);
                    foe.prize |= matches!(outcome, Outcome::Hurt | Outcome::Killed);
                }
                foe.struck(npc, force);
            }
        }
    }

    pub fn draw(&self) -> Vec<Fixed> {
        let mut out = Vec::new();
        for (foe, npc) in self.foes.iter().zip(self.npcs).filter(|(f, _)| !f.hidden) {
            let alpha = foe.fighter.death.as_ref().filter(|_| foe.bones.as_ref().is_none_or(|b| b.spent)).map_or(1.0, |d| ((d.at + BODY_TIME - foe.fighter.time) / FADE).clamp(0.0, 1.0));
            if alpha > 0.0 {
                let position = (foe.position.0 * UNIT, foe.position.1 * UNIT);
                let mut gear = foe.gear.clone();
                if foe.fighter.empty_handed() {
                    gear.weapon = None;
                }
                if foe.beast.is_some() && foe.fighter.striking {
                    gear.skin.extend([npc.look.jaws()]);
                }
                out.extend(actors::draw(self.hero.assets_of(npc), &npc.look, &gear, &foe.stance, position, foe.facing_left, alpha));
            }
        }
        out
    }

    /// Barres de vie à montrer au-dessus des adversaires touchés.
    pub fn bars(&self) -> Vec<Bar> {
        let shown = |(foe, npc): (&Foe, &Npc)| {
            let alpha = if npc.traits.show_health { 1.0 } else { foe.fighter.shown.min(1.0) };
            (foe.fighter.alive() && !npc.traits.hide_health && alpha > 0.0).then(|| Bar {
                position: (foe.position.0 * UNIT, foe.position.1 * UNIT),
                below: npc.spawn.size.1 * 0.525 * UNIT,
                health: (foe.fighter.health / foe.fighter.max_health).clamp(0.0, 1.0),
                alpha,
            })
        };
        self.foes.iter().zip(self.npcs).filter_map(shown).collect()
    }

    /// Ceux dont la santé s'affiche en haut de l'écran tant qu'ils se battent : nom et part restante.
    pub fn champions(&self) -> Vec<(&str, f32)> {
        let fights = |(f, n): &(&Foe, &Npc)| n.traits.top_health && f.angry && f.fighter.alive() && !f.absent && !f.hidden && f.traits.team != self.hero.traits().team;
        self.foes.iter().zip(self.npcs).filter(fights).map(|(f, n)| (n.look.name.as_str(), (f.fighter.health / f.fighter.max_health).clamp(0.0, 1.0))).collect()
    }

    /// Boucliers levés : centre en pixels, orientation, garde.
    pub fn shields(&self) -> Vec<((f32, f32), bool, combat::Guard)> {
        let raised = self.foes.iter().filter(|f| f.fighter.shield_up);
        raised.filter_map(|f| Some(((f.position.0 * UNIT, f.position.1 * UNIT), f.facing_left, f.gear.guard?))).collect()
    }

    /// (classe, santé, vivant, état d'un animal et sa place) de chacun, pour les vérifications.
    pub fn report(&self) -> Vec<(&str, f32, bool, String)> {
        self.foes.iter().zip(self.npcs).filter(|(f, n)| !f.absent && !(n.summoned() && f.gone())).map(|(f, n)| (n.spawn.class.as_str(), f.fighter.health, f.fighter.alive(), {
            let state = f.bones.as_ref().map(|b| if b.spent { "en poussière" } else { "en morceaux" }).or(f.beast.as_ref().map(Beast::state)).or(f.errand.map(|_| "en route")).or(f.scared.map(|_| "a peur")).or(f.prey.map(|_| "se bat")).or(f.angry.then(|| match f.hunt {
                Some(Hunt { roam: Some(_), .. }) => "fouille",
                Some(Hunt { sees: false, .. }) => "cherche",
                _ => "en colère",
            })).or(f.following.then_some("suit")).or((f.strayed && f.stride != Stride::Stay).then_some("rentre")).or((f.stride != Stride::Stay).then_some("marche"));
            state.map_or(String::new(), |s| format!(" {s} {:.1},{:.1}", f.position.0, f.position.1))
        })).collect()
    }
}

impl<'a> Foe<'a> {
    fn new(hero: &'a Hero, npc: &'a Npc, i: usize) -> Self {
        let moves = hero.moves_of(npc);
        let start = npc.rest().iter().find_map(|n| moves.find(n)).unwrap_or(0);
        let mut animation = Player::new(moves.anims, start);
        // Décalage : tous ne respirent pas en même temps.
        let duration = moves.anims[start].duration();
        let (anim, k, local) = animation.update(if duration > 0.0 { (i as f32 * 0.37) % duration } else { 0.0 });
        let mut fighter = Fighter::new(moves, &npc.traits);
        fighter.health = npc.health.unwrap_or(fighter.health);
        let facing_left = npc.spawn.facing_left;
        let mut stance = Stance { main: Frame { anim, k, poses: anim.world(k, &local) }, blend: None };
        let turret = (npc.look.kind == Nature::Sentry).then(|| {
            let (arms, ally) = (&npc.gear.arms, npc.summoned());
            let model = Model { rotation: npc.spawn.rotation, sight: npc.traits.sight, reach: arms.reach, pace: arms.throw_pace() * if ally { 1.0 } else { difficulty().foe_charge() }, nerve: npc.traits.nerve };
            let turret = Turret::new(model, npc.spawn.id);
            stance = turret.stance(&mut animation, moves, facing_left);
            turret
        });
        let mut traits = npc.traits.clone();
        let stone = npc.traits.statue.as_deref().and_then(|s| moves.find(s));
        if let Some(pose) = stone {
            animation = Player::new(moves.anims, pose);
            let (anim, k, local) = animation.update(0.0);
            stance = Stance { main: Frame { anim, k, poses: anim.world(k, &local) }, blend: None };
        }
        let old = npc.spawn.state == "DEAD" && npc.traits.reforms.is_some();
        let bones = npc.traits.reforms.filter(|_| old).map(|reforms| Bones::new(reforms, true, npc.spawn.id));
        if old {
            fighter.die(facing_left, facing_left);
        }
        // En attendant Crowd::heed : tout ce qui demande un déclencheur attend.
        traits.untouchable |= npc.part.untouchable.is_some();
        traits.no_death |= npc.part.no_death.is_some();
        Foe {
            legs: Legs::new(npc.spawn.id),
            tasks: vec![],
            errand: None,
            haste: None,
            arrived: false,
            leash: None,
            following: false,
            up: false,
            brisk: true,
            stride: Stride::Stay,
            sailing: false,
            feuds: vec![],
            spared: npc.part.spared.is_some(),
            prey: None,
            grudge: None,
            scared: None,
            strayed: false,
            mood: npc.spawn.mood.clone(),
            stays: false,
            bones,
            swims: None,
            lane: (0.0, vec![]),
            rope: None,
            adrift: 0.0,
            leaves: None,
            left: false,
            stone,
            pounds: None,
            next_pound: 4.0,
            tumble: None,
            next_tumble: 2.0,
            mount: None,
            seat: None,
            wings: None,
            prize: false,
            exile: None,
            drops: 0.0,
            detour: (0.0, 1.0),
            mark: None,
            tongue: Tongue::default(),
            tic: None,
            waves: false,
            hunt: None,
            crimes: vec![],
            alarm: None,
            sulks: 0.0,
            traits,
            absent: false,
            hidden: npc.part.hidden.is_some(),
            idle: false,
            acting: None,
            pose: None,
            said: npc.said.clone(),
            animation,
            fighter,
            gear: npc.gear.clone(),
            other: npc.far.clone(),
            body: None,
            position: (npc.spawn.position.0 / UNIT, npc.spawn.position.1 / UNIT),
            facing_left,
            stance,
            angry: false,
            next_attack: 0.0,
            heading: 0.0,
            ground: None,
            looted: old,
            turret,
            beast: npc.look.kind.beast().then(|| {
                let (arms, home) = (&npc.gear.arms, (npc.spawn.position.0 / UNIT, npc.spawn.position.1 / UNIT));
                let jaws = Jaws { near: arms.near, reach: arms.reach, run_past: arms.run_past };
                let mut beast = Beast::new(npc.look.kind, npc.traits.wild.clone(), &npc.spawn.mood, home, npc.spawn.id);
                beast.jaws = jaws;
                beast
            }),
        }
    }

    /// Son AIState.
    fn state(&self, npc: &Npc) -> String {
        let gaze = self.held(npc);
        let state = match &self.beast {
            Some(beast) => beast.temper(),
            None if self.scared.is_some() || self.exile.is_some() || self.fighter.burning().is_some() && !npc.traits.fearless => "SCARED",
            None if self.prey.is_some() => if self.tongue.sees { "COMBAT" } else { "FINDENEMY" },
            None if self.angry => match self.hunt {
                Some(Hunt { roam: Some(_), .. }) => "LOSTENEMY",
                Some(Hunt { sees: false, .. }) => "FINDENEMY",
                _ => "COMBAT",
            },
            None if self.errand.is_some() => "GOTO",
            None if self.following => "FOLLOW",
            None if gaze.is_some() => gaze.unwrap_or_default(),
            None if self.sulks > self.fighter.time => "RETURN_ENEMYLOST",
            None if self.strayed => "RETURN",
            None if matches!(self.mood.as_str(), "" | "NONE") => "STATIONARY",
            None => self.mood.as_str(),
        };
        state.to_string()
    }

    /// L'humeur où le met celui qu'il regarde, et qui l'arrête.
    fn held<'n>(&self, npc: &'n Npc) -> Option<&'n str> {
        self.tongue.gaze.map(|g| npc.part.gazes[g.0].state.as_str()).filter(|s| matches!(*s, "THREATEN" | "COWER" | "ONGUARD" | "STATIONARY"))
    }

    /// Jusqu'où il poursuit celui qu'il voit (FocusLostDistance).
    fn reach(&self, npc: &Npc) -> f32 {
        let lost = npc.part.crimes.iter().filter(|c| !c.scares).map(|c| c.lost);
        lost.chain(self.traits.attacks_within).fold(LOST, f32::max)
    }

    /// Il n'en veut plus au joueur, et rentre.
    fn relent(&mut self, npc: &Npc) {
        self.strayed |= self.angry || self.up && self.scared.is_none() && distance(self.position, (npc.spawn.position.0 / UNIT, npc.spawn.position.1 / UNIT)) > 4.0;
        (self.angry, self.grudge, self.hunt, self.alarm) = (false, None, None, None);
        (self.swims, self.mark) = (None, None);
    }

    /// Il ne le voit plus : il court où il l'a vu, puis fouille les environs.
    fn search(&mut self, npc: &Npc, hunt: Hunt, paths: &Graph, solids: &[Solid], index: usize) -> Wants {
        let at = self.position;
        let mut goal = hunt.roam.unwrap_or(hunt.trail);
        if hunt.roam.is_none() && self.fighter.time - hunt.seen > 5.0 && distance(at, goal) < 5.0 {
            let near: Vec<Vec2> = paths.points.iter().filter(|p| !p.flying && distance(p.at, at) < 100.0).map(|p| p.at).collect();
            goal = near.get((self.legs.roll() * near.len() as f32) as usize).copied().unwrap_or(goal);
            self.hunt = Some(Hunt { roam: Some(goal), ..hunt });
        }
        if distance(at, goal) < 3.0 || self.fighter.busy() {
            return Wants::default();
        }
        if self.ground.is_none() && self.body.is_some() {
            self.take_wing(npc, goal, true, paths, solids, index);
            if self.wings.is_some() {
                self.facing_left = goal.0 < at.0;
                return Wants::default();
            }
        }
        let slow = self.up && self.body.as_ref().is_none_or(|b| b.velocity.0.abs() < 0.5);
        (self.brisk, self.strayed) = (true, true);
        self.stride = self.legs.toward(at, self.grounded(), slow, false, goal, paths, solids);
        Wants::default()
    }

    /// Il finit son geste et reprend sa pose.
    fn rest(&mut self, npc: &Npc, moves: Moves) {
        if std::mem::take(&mut self.waves) {
            self.fighter.speech = None;
        }
        if self.tic.take().is_some() && self.acting.is_none() {
            if let Some(rest) = npc.rest().iter().find_map(|n| moves.find(n)) {
                self.animation.transition_to(rest, 0.3);
            }
        }
    }

    /// Un pas d'animal. `sense` : ce qu'il perçoit du joueur, s'il y en a un.
    fn prowl(&mut self, npc: &Npc, hero: &'a Hero, sense: Option<&Sense>, prey: Option<(Rival, f32)>, order: Option<Order>, paths: &Graph, solids: &[Solid]) {
        let Some(mut beast) = self.beast.take() else { return };
        if !self.gone() && !beast.asleep(self.position, sense) {
            self.wake(npc);
            let hunted = prey.map(|(rival, _)| Sense { hero: rival.at, alive: rival.alive, noise: 0.0, threat: false, hostile: false });
            let (sense, sight) = (hunted.as_ref().or(sense), prey.map(|p| p.1).or(self.traits.attacks_within));
            let moves = hero.moves_of(npc);
            self.fighter.burn(&npc.traits, self.facing_left, false);
            self.fighter.act(Wants::default(), &self.gear.arms, "", false, &self.animation);
            if let Some(body) = &mut self.body {
                if self.fighter.alive() {
                    beast.hobbled = self.fighter.snared();
                    self.ground = if let Some(order) = order { beast.steer(body, self.ground, &mut self.facing_left, order, solids, moves) } else { beast.live(body, self.ground, &mut self.facing_left, sight, sense, paths, solids, moves) };
                } else {
                    body.friction = 4.0;
                    self.ground = footing(&body.step(solids, STEP));
                }
                self.position = body.position;
                self.stance = beast.animate(&mut self.animation, moves, body, self.ground, self.facing_left, self.fighter.alive());
            }
            self.fighter.stepped = self.animation.trigger.take();
            self.tread(npc, solids);
            if beast.bites {
                let speed = self.body.as_ref().map_or(0.0, |b| b.velocity.0.abs());
                self.fighter.bite(&self.gear.arms, speed);
            }
            self.angry = beast.hunting() && prey.is_none();
            let limbs = self.limbs(npc, hero);
            self.fighter.aim(&limbs, &self.gear.arms, self.position, solids);
        }
        self.beast = Some(beast);
    }

    /// Un pas de sentinelle : elle ne quitte pas sa place. `seen` : sa cible.
    fn stand(&mut self, npc: &Npc, hero: &'a Hero, seen: Option<Vec2>, solids: &[Solid]) {
        let Some(mut turret) = self.turret.take().filter(|_| !self.gone()) else { return };
        let moves = hero.moves_of(npc);
        self.fighter.burn(&npc.traits, self.facing_left, false);
        self.fighter.act(Wants::default(), &self.gear.arms, "", false, &self.animation);
        if self.fighter.alive() {
            if turret.watch(self.position, seen, moves) {
                self.fighter.loosed = Some(1.0);
            }
            self.facing_left = turret.facing_left(self.position, self.facing_left);
            self.stance = turret.stance(&mut self.animation, moves, self.facing_left);
        } else {
            turret.scatter(&mut self.stance, self.position, self.facing_left, solids);
        }
        self.turret = Some(turret);
    }

    /// Où l'histoire, le joueur ou l'habitude le mènent : règle ses jambes, et rend ce qu'entraîne son arrivée.
    fn travel(&mut self, npc: &Npc, hero: Option<Vec2>, truce: bool, paths: &Graph, solids: &[Solid]) -> Option<Event> {
        self.stride = Stride::Stay;
        let time = self.fighter.time;
        if self.leaves.is_some_and(|t| t < time) {
            self.dismiss();
            self.left = true;
        }
        let lying = matches!(npc.spawn.state.as_str(), "ONCHAIR" | "DEAD" | "GROUND") && npc.traits.reforms.is_none();
        if !self.fighter.alive() || self.hidden && self.tasks.is_empty() || self.acting.is_some() || truce {
            return None;
        }
        let at = self.position;
        if let Some(goal) = self.exile {
            let slow = self.body.as_ref().is_none_or(|b| b.velocity.0.abs() < 0.5) && self.up;
            (self.angry, self.prey, self.brisk) = (false, None, true);
            if distance(at, goal) < 5.0 || hero.is_none_or(|h| distance(h, at) > 75.0) {
                self.dismiss();
                self.left = true;
            } else {
                self.stride = self.legs.toward(at, self.grounded(), slow, true, goal, paths, solids);
            }
            return None;
        }
        let fit = self.fighter.health / self.fighter.max_health;
        let current = self.errand;
        let near = |(x, y): Vec2| hero.is_some_and(|h| (h.0 - at.0).abs() <= x && (h.1 - at.1).abs() <= y);
        let moods = |list: &[String]| list.iter().any(|m| match m.as_str() {
            "COMBAT" | "FINDENEMY" => self.angry || self.prey.is_some(),
            "GOTO" => current.is_some(),
            _ => !self.angry && self.prey.is_none(),
        });
        let task = self.tasks.iter().rev().copied().find(|(i, _)| {
            let e = &npc.part.errands[*i];
            e.range.is_none_or(|(on, off)| near(if current == Some(*i) { off } else { on }))
                && (e.moods.is_empty() || moods(&e.moods))
                && !moods(&e.never)
                && (e.health.0..=e.health.1).contains(&fit)
        });
        if task.map(|t| t.0) != current {
            (self.errand, self.arrived) = (task.map(|t| t.0), false);
        }
        // Un corps qui n'a pas encore bougé repose où l'éditeur l'a mis.
        let slow = self.body.as_ref().is_none_or(|b| b.velocity.0.abs() < 0.5) && self.up;
        let grounded = self.grounded();
        if let Some((i, goal)) = task {
            let e = &npc.part.errands[i];
            self.following = false;
            // Les pieds comptent : le but est parfois un peu plus haut ou plus bas que le centre.
            let off = (goal.0 - at.0).hypot(((goal.1 - at.1).abs() - 4.0).max(0.0));
            if off < e.stop.max(1.5) {
                if e.look != 0.0 {
                    self.facing_left = e.look < 0.0;
                }
                if e.remove {
                    self.leaves = self.leaves.or(Some(time + 2.5));
                }
                return (!std::mem::replace(&mut self.arrived, true)).then(|| e.arrive.clone()).flatten();
            }
            self.brisk = !e.walk;
            self.stride = self.legs.toward(at, grounded, slow, true, goal, paths, solids);
            // Hors de vue et coincé, il y est : l'histoire ne doit pas l'attendre.
            if self.legs.stuck() > 0.9 && hero.is_none_or(|h| distance(h, at) > 70.0 && distance(h, goal) > 70.0) {
                self.stride = Stride::Climb(goal);
            }
            return None;
        }
        if let Some((until, haven, from)) = self.scared {
            self.following = false;
            if time > until {
                (self.scared, self.strayed) = (None, true);
            } else if !lying && npc.spawn.state != "SITTING" {
                let haven = haven.filter(|h| distance(*h, at) > 4.0 && self.legs.stuck() < 0.9).or_else(|| self.legs.refuge(at, from, paths));
                self.scared = Some((until, haven, from));
                if let Some(haven) = haven {
                    (self.brisk, self.stride) = (true, self.legs.toward(at, grounded, slow, false, haven, paths, solids));
                }
            }
            return None;
        }
        if self.angry || self.prey.is_some() {
            self.following = false;
            return None;
        }
        let Some(hero) = hero else { return None };
        let far = distance(hero, at);
        let leash = self.leash.as_ref().filter(|f| !lying && far < if self.following { f.lost } else { f.within } && (f.keen || self.following || clear(solids, at, hero)));
        self.following = leash.is_some();
        if let Some(f) = leash {
            if far > f.near {
                self.brisk = far > f.run;
                self.stride = self.legs.toward(at, grounded, slow, false, hero, paths, solids);
            } else if (hero.0 - at.0).abs() > 1.0 {
                self.facing_left = hero.0 < at.0;
            }
        } else if self.strayed && !lying {
            // CheckToReturn : il regagne sa place.
            let home = (npc.spawn.position.0 / UNIT, npc.spawn.position.1 / UNIT);
            if npc.pool.is_some() || distance(home, at) < 4.0 || self.legs.stuck() > 0.9 {
                self.strayed = false;
                if distance(home, at) < 4.0 {
                    self.facing_left = npc.spawn.facing_left;
                }
            } else {
                self.brisk = distance(home, at) > 100.0;
                self.stride = self.legs.toward(at, grounded, slow, false, home, paths, solids);
            }
        } else if self.mood.starts_with("WANDER") && !lying && npc.spawn.state != "SITTING" && far < 90.0 && self.held(npc).is_none() {
            self.brisk = self.mood != "WANDER";
            self.stride = self.legs.wander(at, paths);
        }
        None
    }

    /// De quoi lui porter un coup qui ne vise pas d'os précis.
    fn target<'t>(&'t mut self, i: usize) -> Target<'t, 'a> {
        let (center, facing_left) = (self.position, self.facing_left);
        Target { id: i + 1, fighter: &mut self.fighter, guard: self.gear.guard.as_mut(), traits: &self.traits, limbs: &[], center, facing_left, player: false }
    }

    /// HumanDeadUpdate d'un squelette : vrai tant que ses os sont à terre.
    fn rebuild(&mut self, npc: &Npc, hero: &'a Hero, player: Option<Vec2>, solids: &[Solid]) -> bool {
        let Some(reforms) = npc.traits.reforms.filter(|_| !self.fighter.alive() && !self.absent) else { return false };
        if self.gone() {
            return true;
        }
        let mut bones = self.bones.take().unwrap_or_else(|| Bones::new(reforms, false, npc.spawn.id));
        self.fighter.act(Wants::default(), &self.gear.arms, "", false, &self.animation);
        if let Some(body) = self.body.as_mut().filter(|b| b.velocity != (0.0, 0.0) || self.ground.is_none()) {
            // Le corps s'immobilise où il est tombé.
            self.ground = footing(&body.step(solids, STEP));
            self.position = body.position;
        }
        self.stance.blend = None;
        if !bones.lie(&mut self.stance.main.poses, self.position, self.facing_left, player, solids) {
            self.bones = Some(bones);
            return true;
        }
        let (time, moves) = (self.fighter.time, hero.moves_of(npc));
        self.fighter = Fighter::new(moves, &npc.traits);
        self.fighter.time = time;
        (self.angry, self.up, self.strayed) = (false, true, false);
        noise::cue("Creature_Skeleton_Reform", self.position);
        false
    }

    /// Une bête que l'histoire envoie quelque part : son but, et ce qu'entraîne son arrivée.
    fn roam(&mut self, npc: &Npc) -> Option<Event> {
        let (at, fit) = (self.position, self.fighter.health / self.fighter.max_health);
        let beast = self.beast.as_mut().filter(|b| !b.led && !npc.part.errands.is_empty() && self.fighter.alive() && !self.absent)?;
        let task = self.tasks.iter().rev().find(|(i, _)| (npc.part.errands[*i].health.0..=npc.part.errands[*i].health.1).contains(&fit));
        if task.map(|t| t.0) != self.errand {
            (self.errand, self.arrived) = (task.map(|t| t.0), false);
        }
        let Some(&(i, goal)) = task else {
            beast.goal = None;
            return None;
        };
        let errand = &npc.part.errands[i];
        beast.goal = Some(goal);
        if distance(at, goal) > errand.stop.max(4.0) {
            return None;
        }
        beast.goal = None;
        if errand.remove {
            self.dismiss();
            self.left = true;
        }
        (!std::mem::replace(&mut self.arrived, true)).then(|| errand.arrive.clone()).flatten()
    }

    /// Il quitte la scène : ni mort, ni butin.
    /// Il sert le joueur : ses règles ne dépendent d'aucun mot.
    fn enlist(&mut self, npc: &Npc) {
        if npc.look.kind == Nature::Sentry {
            return;
        }
        self.leash = npc.part.follows.first().cloned();
        self.feuds = (0..npc.part.feuds.len()).collect();
        (self.up, self.stays) = (true, true);
        self.wake(npc);
    }

    fn dismiss(&mut self) {
        (self.absent, self.looted) = (true, true);
        self.fighter.retire();
    }

    fn kill(&mut self, npc: &Npc) {
        self.fighter.health = 0.0;
        self.fighter.die(false, self.facing_left);
        self.wake(npc);
    }

    fn gone(&self) -> bool {
        self.bones.as_ref().is_none_or(|b| b.spent) && self.fighter.death.as_ref().is_some_and(|d| self.fighter.time > d.at + BODY_TIME)
    }

    /// IA de combat minimale : il approche à pied, fait face, pare et frappe à portée.
    /// Sauts, échelles, fuite et appels à l'aide d'AI.cs ne sont pas portés.
    fn decide(&mut self, npc: &Npc, moves: Moves, rival: Rival, prey: bool, ally: bool, paths: &Graph, solids: &[Solid], hostile: bool, index: usize) -> Wants {
        // AIState.SCARED : en feu, il s'enfuit sans plus se battre.
        if self.fighter.burning().is_some() && self.fighter.alive() && !npc.traits.fearless {
            let away = if self.position.0 < rival.at.0 { -1.0 } else { 1.0 };
            if let Some(way) = [away, -away].into_iter().find(|w| self.open_way(npc, *w, solids)) {
                (self.heading, self.facing_left) = (way, way < 0.0);
            }
            return Wants::default();
        }
        if self.gear.arms.hands || (ally && !prey) || !self.fighter.alive() || !rival.alive {
            return Wants::default();
        }
        let to = rival.at;
        let (dx, dy) = (to.0 - self.position.0, to.1 - self.position.1);
        let distance = dx.hypot(dy);
        if !self.angry && !prey {
            let sight = if hostile { Some(50.0) } else { self.traits.attacks_within };
            let wall = |s: &Solid| s.kind == Kind::Plain && s.shape.crossed(self.position, to);
            // IgnoreLOS : rien ne lui cache le joueur.
            let keen = self.feuds.iter().map(|r| &npc.part.feuds[*r]).any(|f| f.through && f.mood == Mood::Fight && f.aims("player"));
            self.angry = sight.is_some_and(|d| distance < d) && (keen || !solids.iter().any(wall));
            self.next_attack = self.fighter.time + 0.5;
        }
        if !self.angry && !prey {
            return Wants::default();
        }
        (self.stride, self.heading) = (Stride::Stay, 0.0);
        if let Some(hunt) = self.hunt.filter(|h| !h.sees && !prey) {
            return self.search(npc, hunt, paths, solids, index);
        }
        (self.swims, self.mark) = (Some(to), Some(to));
        if dx.abs() > 0.5 && !self.fighter.busy() {
            self.facing_left = dx < 0.0;
        }
        // Arc ou javelot de loin, l'autre arme de près (AIRangeThrowMin, avec un peu de marge).
        let swap = self.other.as_ref().is_some_and(|other| if other.arms.ranged { distance > 18.0 && distance < other.arms.throw_reach } else { distance < 13.0 });
        if let Some(other) = self.other.as_mut().filter(|_| swap && !self.fighter.busy()) {
            if let (Some(new), Some(old)) = (&mut other.guard, self.gear.guard) {
                new.strength = old.strength;
            }
            std::mem::swap(&mut self.gear, other);
            self.next_attack = self.next_attack.max(self.fighter.time + 0.5);
        }
        if let Some(stomp) = npc.stomp.as_ref().filter(|s| distance < s.reach && self.next_pound < self.fighter.time && self.grounded() && !self.fighter.busy() && self.wings.is_none()) {
            if let Some(pose) = moves.find(&stomp.gesture) {
                let (time, anim) = (self.fighter.time, &moves.anims[pose]);
                self.pose = Some((pose, time + anim.duration()));
                self.pounds = Some(time + stomp.frame / anim.frame_rate.max(1) as f32);
                self.next_pound = time + stomp.every * (0.8 + 0.4 * self.legs.roll());
                self.next_attack = self.next_attack.max(time + anim.duration());
            }
        }
        if self.pose.is_some_and(|p| p.1 > self.fighter.time) {
            return Wants::default();
        }
        self.take_wing(npc, to, prey, paths, solids, index);
        let arms = &self.gear.arms;
        let near = dx.abs() < arms.reach && dy.abs() < npc.spawn.size.1 * 0.75;
        // Trop loin il avance, trop près il recule : collé au joueur, son arme passerait derrière.
        let (far, close) = (dx.abs() > arms.reach * 0.85, dx.abs() < arms.near * 0.95 && !self.fighter.busy());
        if let Some((ammo, _)) = self.gear.missile.as_ref().filter(|_| arms.ranged) {
            // Archer : il tire de loin dès que la vue est dégagée, sans se rapprocher.
            let wall = |s: &Solid| s.opaque() && s.shape.crossed(self.position, to);
            let clear = distance < arms.throw_reach && !solids.iter().any(wall);
            let throw = clear && self.next_attack < self.fighter.time && self.fighter.charge == 0.0;
            if throw {
                self.next_attack = self.fighter.time + 3.0 + (index % 4) as f32 * 0.4;
            }
            let shot = Wants { throw, aim: Some(ammo.aim(self.position, to)), hold: self.fighter.charge < 1.0, ..Wants::default() };
            // Un compagnon s'approche entre deux lancers.
            if throw || !npc.summoned() || self.fighter.busy() {
                return shot;
            }
        }
        // Un géant a les bras à hauteur d'un pont de navire.
        let tall = npc.spawn.size.1 * 0.75;
        // Trop grand pour les points de passage, il va droit sur ce qu'il voit.
        let strides = npc.look.kind == Nature::Giant && distance < self.traits.attacks_within.unwrap_or(0.0) && clear(solids, self.position, to);
        if (distance < LOST || strides) && dy.abs() < tall.max(15.0) && (far || close) {
            let way = if (dx < 0.0) == far { -1.0 } else { 1.0 };
            if self.open_way(npc, way, solids) {
                self.heading = way;
            }
        }
        if self.heading == 0.0 && (far || dy.abs() > tall.max(8.0)) && !self.fighter.busy() && distance < if prey { 110.0 } else { self.reach(npc) } {
            // UseWaypoints : un étage, un trou ou un mur les sépare, il fait le tour.
            let slow = self.up && self.body.as_ref().is_none_or(|b| b.velocity.0.abs() < 0.5);
            (self.brisk, self.strayed) = (true, true);
            self.stride = self.legs.toward(self.position, self.grounded(), slow, false, to, paths, solids);
            if self.detour.0 > self.fighter.time {
                self.stride = Stride::Go(self.detour.1);
            } else if self.legs.lost() && dy > 8.0 && dx.abs() < 12.0 && self.grounded() && self.drops > 0.0 && self.fighter.time - self.drops < 0.3 {
                // Ce sol-là ne se traverse pas.
                self.detour = (self.fighter.time + 1.0 + self.legs.roll(), if self.legs.roll() < 0.5 { -1.0 } else { 1.0 });
                self.drops = 0.0;
            } else if self.legs.lost() && dy > 8.0 && dx.abs() < 12.0 && self.grounded() {
                (self.drops, self.stride) = (self.fighter.time + 0.3, Stride::Stay);
            }
        }
        if npc.traits.colossal {
            return self.duel(near, distance, dx, dy);
        }
        // CombatState.ROLLPASS : il roule sous la garde de l'autre et se retrouve dans son dos.
        if npc.traits.rolls > 0.0 && rival.armed && self.next_tumble < self.fighter.time && dx.abs() < arms.reach + 4.0 && dy.abs() < tall && self.grounded() && self.fighter.nimble() && self.fighter.charge == 0.0 {
            self.next_tumble = self.fighter.time + 2.0;
            if self.legs.roll() < npc.traits.rolls && self.open_way(npc, dx.signum(), solids) {
                self.tumble = Some((self.fighter.time + 0.6, dx.signum()));
                self.fighter.drop_guard();
                self.fighter.douse();
                let hard = npc.traits.timbre.skin == Skin::Hard;
                noise::cue(if hard { "Creature_Skeleton_Roll" } else { "Movement_Roll" }, self.position);
                return Wants::default();
            }
        }
        // Human.cs : il pare quand l'autre charge ou frappe.
        let shield = near && self.gear.guard.is_some() && rival.threat;
        let attack = near && !shield && !arms.ranged && self.next_attack < self.fighter.time;
        if attack {
            // Un rythme propre à chacun, sans hasard.
            self.next_attack = self.fighter.time + 1.4 + (index % 4) as f32 * 0.25;
        }
        // Son bras suit l'adversaire, plus haut ou plus bas que lui.
        let look = (near && !self.fighter.busy() || self.fighter.charge > 0.0 || self.fighter.striking).then(|| (-dy).atan2(dx.abs().max(2.0)).clamp(-0.7, 0.7));
        Wants { attack, shield, look, ..Wants::default() }
    }

    /// AI.cs, EndGiant : un coup d'estoc, d'en haut ou d'en bas, puis trois secondes derrière son bouclier.
    fn duel(&mut self, near: bool, far: f32, dx: f32, dy: f32) -> Wants {
        let now = self.fighter.time;
        if self.adrift > now {
            // DisableAirControl : le coup reçu l'emporte.
            self.heading = 0.0;
        } else if far < 1000.0 && self.heading == 0.0 && dx.abs() > self.gear.arms.reach * 0.85 {
            self.heading = dx.signum();
        }
        self.stride = Stride::Stay;
        let attack = near && self.next_attack < now && self.adrift <= now && !self.fighter.busy() | self.fighter.shield_up && self.fighter.charge == 0.0;
        if attack {
            self.next_attack = now + 4.0;
        }
        let shield = !attack && self.next_attack - now < 3.0 && self.next_attack > now && self.fighter.charge == 0.0 && !self.fighter.striking;
        let side = self.legs.roll();
        Wants { attack, shield, up: side < 0.3, down: (0.3..0.6).contains(&side), look: Some((-dy).atan2(dx.abs().max(2.0)).clamp(-0.7, 0.7)), ..Wants::default() }
    }

    /// AIState.COMBAT d'un personnage ailé : il fond sur sa cible, ou la tient sous ses traits d'en haut.
    fn take_wing(&mut self, npc: &Npc, to: Vec2, prey: bool, paths: &Graph, solids: &[Solid], index: usize) {
        let Some(wing) = npc.traits.winged.filter(|_| !self.fighter.shaken()) else { return };
        let (at, arms) = (self.position, &self.gear.arms);
        if distance(at, to) > if prey || self.stays { 250.0 } else { self.reach(npc) } {
            return;
        }
        let seen = clear(solids, at, to);
        if wing.walks && self.ground.is_some() && seen && (to.1 - at.1).abs() < 6.0 && !arms.ranged {
            // Fly_GroundWalk : à terre, face à lui, il court.
            return;
        }
        let side = if at.0 < to.0 { -1.0 } else { 1.0 };
        let goal = if seen && arms.ranged {
            let perch = (to.0 + side * (18.0 + (index % 3) as f32 * 4.0), to.1 - 9.0 - (index % 2) as f32 * 3.0);
            if clear(solids, at, perch) { perch } else { at }
        } else if seen {
            (to.0 + side * arms.reach * 0.7, to.1 - 0.5)
        } else {
            if self.lane.0 < self.fighter.time {
                self.lane = (self.fighter.time + 2.0 + self.legs.roll(), paths.route(at, to, FLYER, solids));
            }
            while self.lane.1.first().is_some_and(|p| distance(paths.points[*p].at, at) < 4.0) {
                self.lane.1.remove(0);
            }
            self.lane.1.first().map_or(at, |p| paths.points[*p].at)
        };
        // AIMaxSpeedRandom_Fly : de la moitié à toute sa vitesse.
        self.wings = Some((goal, npc.traits.wild.fly * (0.5 + 0.25 * (index % 3) as f32)));
    }

    /// Celui dont les ailes sont toujours ouvertes flotte au-dessus de sa place.
    fn hover(&mut self, npc: &Npc, index: usize) {
        let rests = npc.traits.winged.is_some_and(|w| w.always && !w.walks) && self.wings.is_none() && self.stride == Stride::Stay && self.heading == 0.0;
        if rests && self.fighter.alive() && !self.hidden && !self.fighter.shaken() && !self.absent {
            let home = (npc.spawn.position.0 / UNIT, npc.spawn.position.1 / UNIT);
            let sway = (self.fighter.time * 1.3 + index as f32).sin() * 0.8;
            self.wings = Some(((home.0, home.1 - 1.5 + sway), npc.traits.wild.fly * 0.5));
        }
    }

    /// Ni mur devant, ni vide.
    fn open_way(&self, npc: &Npc, way: f32, solids: &[Solid]) -> bool {
        let ahead = (self.position.0 + way * 3.0, self.position.1);
        let feet = (ahead.0, ahead.1 + npc.spawn.size.1 / 2.0 + 3.0);
        let wall = solids.iter().any(|s| s.kind == Kind::Plain && s.shape.crossed(self.position, ahead));
        !wall && solids.iter().any(|s| s.shape.crossed(ahead, feet))
    }

    /// Un mur le sépare de sa proie : un triton prend les points de passage des marcheurs, échelles comprises.
    fn thread(&mut self, npc: &Npc, paths: &Graph, solids: &[Solid]) {
        let Some(to) = self.swims.filter(|_| npc.traits.aquatic && self.fighter.alive()) else { return };
        if clear(solids, self.position, to) {
            self.lane = (0.0, vec![]);
            return;
        }
        if self.lane.0 < self.fighter.time {
            let who = Walker { flies: false, jumps: true, climbs: true, swims: false };
            self.lane = (self.fighter.time + 3.0, paths.route(self.position, to, who, solids));
        }
        while let Some(&next) = self.lane.1.first() {
            let at = paths.points[next].at;
            if distance(at, self.position) > 3.5 {
                self.swims = Some(at);
                return;
            }
            self.lane.1.remove(0);
        }
    }

    /// Les pieds au sol ; sans corps physique, il n'a pas bougé de sa place.
    fn grounded(&self) -> bool {
        self.body.is_none() || self.ground.is_some()
    }

    fn step(&mut self, npc: &Npc, hero: &'a Hero, wants: Wants, pools: &[Pool], solids: &[Solid]) {
        if self.gone() {
            return;
        }
        let moves = hero.moves_of(npc);
        self.fighter.charge_speed = if npc.traits.colossal { 1.0 } else { difficulty().foe_charge() };
        self.tumble = self.tumble.filter(|t| t.0 > self.fighter.time && self.fighter.alive() && self.seat.is_none() && self.wings.is_none());
        let wants = if self.tumble.is_some() { Wants::default() } else { wants };
        if self.tumble.is_some() {
            self.wake(npc);
            (self.heading, self.stride) = (0.0, Stride::Stay);
        }
        let root = (npc.traits.rooted && self.fighter.alive()).then_some(self.position);
        if self.seat.is_some() || self.wings.is_some() || root.is_some() {
            (self.heading, self.stride, self.rope) = (0.0, Stride::Stay, None);
            self.swims = None;
        }
        let deep = water::depth(pools, self.position, npc.spawn.size.1).filter(|d| d.0 > 0.0 && !npc.traits.dry && self.fighter.alive()).map(|d| d.0);
        // WaterOnly : sans rien à poursuivre, il reste entre deux eaux.
        if deep.is_some() != self.fighter.muffled && !npc.traits.aquatic {
            self.fighter.muffled = deep.is_some();
            noise::cue(if deep.is_some() { "FX_Water_JumpInto_Outside" } else { "FX_Water_Surfacing" }, self.position);
        }
        let goal = self.swims.take().or((npc.traits.aquatic && deep.is_some()).then_some(self.position));
        if let Some(to) = goal.filter(|_| self.fighter.alive()) {
            self.board(npc, to, deep, pools, solids);
        } else {
            self.rope = None;
        }
        let swims = goal.filter(|_| deep.is_some() && self.rope.is_none()).map(|to| self.moor(to, pools, solids).filter(|_| !npc.traits.aquatic).unwrap_or(to));
        if swims.is_some() {
            (self.stride, self.sailing) = (Stride::Stay, false);
            self.wake(npc);
        }
        let (mut pace, mut gait) = (1.0, None);
        if self.stride != Stride::Stay {
            self.wake(npc);
            self.up = true;
        }
        match (self.stride, &mut self.body) {
            // Sans regarder derrière lui : ni mur ni vide n'arrêtent celui qui suit un chemin, ses points les évitent.
            (Stride::Go(way), _) => (self.heading, self.facing_left) = (way, way < 0.0),
            (Stride::Leap(velocity), Some(body)) => {
                if !self.sailing {
                    self.fighter.leap(underfoot(solids, body.position.0, body.position.1 + npc.spawn.size.1 / 2.0));
                }
                (body.velocity, self.sailing, self.ground) = (velocity, true, None);
                self.facing_left = velocity.0 < 0.0;
            }
            (Stride::Climb(to), Some(body)) => {
                if (to.0 - body.position.0).abs() > 0.05 {
                    self.facing_left = to.0 < body.position.0;
                }
                let flat = (to.1 - body.position.1).abs() < (to.0 - body.position.0).abs();
                gait = moves.find(if flat { "walk" } else { "climb" });
                (body.position, body.velocity, self.position, self.ground) = (to, (0.0, 0.0), to, Some((1.0, 0.0)));
            }
            _ => {}
        }
        if self.heading != 0.0 && self.body.is_none() {
            self.wake(npc);
        }
        if let Some((at, left)) = self.seat.filter(|_| self.fighter.alive()) {
            (self.position, self.facing_left, self.body, self.ground) = (at, left, None, Some((1.0, 0.0)));
            gait = moves.find("riding");
        }
        let flight = self.wings.filter(|_| self.fighter.alive());
        if let Some((to, most)) = flight {
            self.wake(npc);
            if let Some(body) = &mut self.body {
                let (dx, dy) = (to.0 - body.position.0, to.1 - body.position.1);
                let far = dx.hypot(dy).max(0.1);
                let pace = most.min(far * 2.0);
                body.velocity.0 += (dx / far * pace - body.velocity.0) * 0.06;
                body.velocity.1 += (dy / far * pace - body.velocity.1) * 0.06;
                (body.force, body.intent.airborne, body.intent.jumping_down) = ((0.0, -body.weight()), true, dy > 2.0);
                body.step(solids, STEP);
                (self.position, self.ground, self.up) = (body.position, None, true);
                let along = if self.facing_left { -body.velocity.0 } else { body.velocity.0 };
                gait = moves.find(if npc.traits.feathered { "flying-wings-idle" } else if along > 4.0 { "flying-forward" } else if along < -4.0 { "flying-backward" } else { "flying-idle" });
            }
        }
        let climbs = matches!(self.stride, Stride::Climb(_)) || flight.is_some();
        if let Some(body) = self.body.as_mut().filter(|_| !climbs) {
            body.intent.airborne = self.sailing;
            body.intent.jumping_down = self.drops > self.fighter.time;
            body.crouched = self.tumble.is_some();
            if let Some((_, way)) = self.tumble.filter(|t| body.velocity.0 * t.1 < MAX_TUMBLE && self.ground.is_some()) {
                body.force.0 += way * npc.traits.wild.force.max(FORCE) * TUMBLE_FORCE;
            }
            let backing = (self.heading < 0.0) != self.facing_left;
            let limit = if let Some(speed) = self.haste { speed } else if npc.traits.colossal { 15.0 } else if self.fighter.busy() || self.fighter.snared() || backing || !self.brisk || npc.traits.walks { WALK } else if npc.look.kind == Nature::Giant { npc.traits.wild.run.clamp(RUN, 30.0) * 0.8 } else { RUN * 0.8 };
            if let Some((tx, ty)) = self.ground.filter(|_| self.heading != 0.0 && body.velocity.0 * self.heading < limit) {
                let force = npc.traits.wild.force.max(FORCE) * self.heading;
                body.force = (body.force.0 + force * tx, body.force.1 + force * ty);
            }
            if let (Some(deep), Some(to)) = (deep, swims) {
                let way = |d: f32, near: f32| if d.abs() < near { 0.0 } else { d.signum() };
                let reach = if self.lane.1.is_empty() { self.gear.arms.reach * 0.8 } else { 0.5 };
                body.force = (0.0, 0.0);
                water::swim(body, deep, (way(to.0 - body.position.0, reach), way(to.1 - body.position.1, 1.0)), npc.traits.wild.force, npc.spawn.size);
                gait = moves.find(if body.velocity.0.hypot(body.velocity.1) > 5.0 { "swimming-forward" } else { "swimming-idle" });
            }
            let (falling, aloft) = (body.velocity.1, self.ground.is_none());
            let touches = body.step(solids, STEP);
            if let Some(t) = touches.iter().find(|t| t.normal.1 < -0.3).filter(|_| aloft) {
                self.fighter.land(falling, solids[t.solid].surface);
            }
            if let Some(at) = root {
                (body.position, body.velocity) = (at, (0.0, 0.0));
            }
            self.position = body.position;
            self.ground = touches.iter().find(|t| t.normal.1 < -0.3).map(|t| (-t.normal.1, t.normal.0));
            self.sailing &= self.ground.is_none();
            if self.sailing {
                gait = moves.find(if body.velocity.1 < 0.0 { "jump-up" } else { "jump-down" });
            }
            let speed = body.velocity.0.abs();
            if self.heading != 0.0 && speed > 0.5 {
                (gait, pace) = if speed > 8.0 { (moves.find("run"), speed / RUN) } else { (moves.styled("walk", &self.gear.style), speed / WALK) };
                if npc.look.kind == Nature::Giant {
                    pace /= npc.look.size();
                }
            }
        }
        if let Some((_, way)) = self.tumble {
            let back = (way < 0.0) != self.facing_left;
            gait = moves.styled(if back { "rollback" } else { "roll" }, &self.gear.style).or(gait);
            (pace, self.up) = (1.0, true);
        }
        if let Some(fall) = self.fighter.choose_fall(self.position, self.facing_left, solids) {
            let fall = match fall {
                _ if npc.traits.divine && npc.look.kind == Nature::Human => "divine_goddeath",
                _ if npc.look.kind == Nature::Giant && npc.traits.dies.as_deref() == Some("die-forward") => "die-forward",
                "death-quick01" if npc.look.kind == Nature::Giant => "die-forward",
                _ if npc.look.kind == Nature::Giant => "die-up",
                _ => fall,
            };
            if let Some(fall) = moves.find(fall) {
                self.animation.transition_to(fall, 0.1);
            }
        } else if let Some((pose, _)) = self.pose.filter(|p| p.1 > self.fighter.time) {
            self.animation.transition_to(pose, 0.05);
        } else if let Some(acting) = self.acting.or(self.tic).filter(|_| gait.is_none()) {
            self.animation.transition_to(acting, 0.15);
        } else if self.angry || self.prey.is_some() || self.up {
            // Il se lève s'il était assis.
            if let Some(rest) = gait.or_else(|| self.gear.idle(moves)) {
                self.animation.transition_to(rest, 0.2);
            }
        }
        if self.gear.guard.is_some_and(|g| g.strength <= 0.0) {
            self.gear.drop_shield();
        }
        self.fighter.burn(&npc.traits, self.facing_left, false);
        self.fighter.act(wants, &self.gear.arms, self.gear.moveset(), self.gear.guard.is_some(), &self.animation);
        self.stance = self.fighter.advance(&mut self.animation, pace, &self.gear.arms);
        self.tread(npc, solids);
        let limbs = self.limbs(npc, hero);
        self.fighter.aim(&limbs, &self.gear.arms, self.position, solids);
    }

    /// Sa proie est au sec : par où sortir de l'eau. Centre de la corde la plus proche, à hauteur de la surface.
    fn moor(&self, to: Vec2, pools: &[Pool], solids: &[Solid]) -> Option<Vec2> {
        let (i, surface) = self.rope_near(to, pools, solids)?;
        Some((solids[i].shape.center.0, surface + 3.0))
    }

    /// Corde ou échelle qui trempe dans l'eau, et le niveau de celle-ci ; None si la proie nage aussi.
    fn rope_near(&self, to: Vec2, pools: &[Pool], solids: &[Solid]) -> Option<(usize, f32)> {
        if water::depth(pools, to, 1.0).is_some() {
            return None;
        }
        let pool = pools.iter().find(|p| (self.position.0 - p.at.0).abs() < p.half.0)?;
        let surface = pool.at.1 - pool.half.1;
        let hangs = |s: &Solid| s.climbable && s.shape.top() < surface && s.shape.contains((s.shape.center.0, surface)) && distance(s.shape.center, self.position) < 90.0;
        let all = solids.iter().enumerate().filter(|(_, s)| hangs(s));
        all.min_by(|a, b| distance(a.1.shape.center, self.position).total_cmp(&distance(b.1.shape.center, self.position))).map(|(i, _)| (i, surface))
    }

    /// Il empoigne la corde, monte, et prend pied du côté de sa proie.
    fn board(&mut self, npc: &Npc, to: Vec2, deep: Option<f32>, pools: &[Pool], solids: &[Solid]) {
        if self.rope.is_none() && deep.is_some() {
            let near = |i: &usize| (solids[*i].shape.center.0 - self.position.0).abs() < 3.5 && (solids[*i].shape.center.1 - self.position.1).abs() < 12.0;
            self.rope = self.rope_near(to, pools, solids).map(|r| r.0).filter(near);
        }
        let Some(rope) = self.rope.and_then(|i| solids.get(i)) else { return };
        let (x, top) = (rope.shape.center.0, rope.shape.top() - npc.spawn.size.1 / 2.0 - 0.5);
        let mut at = (self.position.0 + rope.motion.0, self.position.1 + rope.motion.1);
        if at.1 > top {
            at = (at.0 + (x - at.0).clamp(-0.15, 0.15), at.1 - 8.0 * STEP);
        } else {
            at.0 += 8.0 * STEP * (to.0 - x).signum();
            if (at.0 - x).abs() > 4.0 {
                self.rope = None;
            }
        }
        self.stride = Stride::Climb(at);
        self.wake(npc);
    }

    fn limbs(&self, npc: &Npc, hero: &Hero) -> Vec<Limb<'a>> {
        let mut limbs = actors::limbs(hero.assets_of(npc), &npc.look, &self.stance, self.position, self.facing_left);
        if matches!(npc.look.kind, Nature::Bird | Nature::Vermin | Nature::Fish) {
            // NoBones : c'est le corps entier que l'on touche (hit_box en garde la moitié).
            let (w, h) = npc.spawn.size;
            limbs.push(Limb { name: "body", center: self.position, rotation: 0.0, size: (w * 2.0, h * 2.0), scale: 1.0, mirrored: false });
        }
        limbs
    }

    fn take_fright(&mut self, from: Vec2) {
        if self.turret.is_none() && self.beast.is_none() && self.fighter.alive() {
            self.scared = Some((self.fighter.time + 4.0 + self.legs.roll() * 9.0, None, from));
            self.prey = None;
        }
    }

    /// Cette règle vaut-elle contre qui vient de le blesser ?
    fn fears(&self, npc: &Npc, species: &str) -> bool {
        let fit = self.fighter.health / self.fighter.max_health;
        self.feuds.iter().map(|r| &npc.part.feuds[*r]).any(|f| f.mood == Mood::Fear && f.aims(species) && (f.health.0..=f.health.1).contains(&fit))
    }

    /// Un autre personnage l'a blessé : il lui en voudra, ou s'enfuit.
    fn struck_by(&mut self, npc: &Npc, who: usize, species: &str, from: Vec2, force: Vec2) {
        if self.turret.is_some() {
            return;
        }
        self.grudge = Some(who);
        self.prize = false;
        if self.fears(npc, species) {
            self.take_fright(from);
        }
        self.beast.iter_mut().for_each(Beast::startle);
        self.jolt(npc, force);
    }

    /// UI_CombatDrum : ce que le joueur entend de ses coups.
    fn drum(&self, before: f32, outcome: Outcome) {
        let lost = before - self.fighter.health;
        let name = match outcome {
            _ if self.traits.timbre.quiet => return,
            Outcome::Killed if self.traits.top_health => "UI_CombatDrum_EnemyKillSpecial_01",
            Outcome::Killed => "UI_CombatDrum_EnemyKill_01",
            Outcome::Hurt if lost > 30.0 => "UI_CombatDrum_EnemyDamageHeavy_01",
            Outcome::Hurt if lost > 13.0 => "UI_CombatDrum_EnemyDamageLight_01",
            _ => return,
        };
        noise::cue(name, self.position);
    }

    /// Les pas de ce moment, selon ce qu'il foule.
    fn tread(&mut self, npc: &Npc, solids: &[Solid]) {
        let (x, feet) = (self.position.0, self.position.1 + npc.spawn.size.1 / 2.0);
        self.fighter.at = self.position;
        self.fighter.tread(|| underfoot(solids, x, feet));
    }

    /// Un coup reçu : il réplique s'il est armé, et le choc le déplace.
    fn struck(&mut self, npc: &Npc, force: Vec2) {
        if self.turret.is_some() {
            return;
        }
        self.grudge = Some(PLAYER);
        if let Some(beast) = &mut self.beast {
            beast.startle();
        } else if self.fears(npc, "player") {
            let from = self.position.0 + if self.facing_left { -3.0 } else { 3.0 };
            self.take_fright((from, self.position.1));
        } else if !self.angry {
            self.angry = true;
            self.next_attack = self.fighter.time + 0.5;
        }
        self.jolt(npc, force);
    }

    fn jolt(&mut self, npc: &Npc, force: Vec2) {
        self.wake(npc);
        if let Some(body) = &mut self.body {
            body.force = (body.force.0 + force.0, body.force.1 + force.1);
        }
    }

    fn wake(&mut self, npc: &Npc) {
        if self.body.is_none() {
            let (w, h) = npc.spawn.size;
            let density = if npc.look.kind.beast() || npc.traits.wild.force > FORCE { npc.traits.wild.density / 2.0 } else { 0.25 };
            self.body = Body::character(self.position, w, h, density);
            self.body.iter_mut().for_each(|b| (b.wades, b.giant, b.hoofed) = (npc.traits.wades, npc.look.kind == Nature::Giant, npc.look.kind == Nature::Ungulate));
        }
    }
}
