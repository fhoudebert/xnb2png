//! Personnages non joueurs : repos, combat contre le joueur, santé et mort.
use crate::beasts::{footing, Beast, Jaws, Sense};
use crate::actors::{self, Fixed, Hero, Kind as Nature, Limb, Npc};
use crate::loot::Spill;
use crate::memory::{Memory, Person};
use crate::shots::{Ammo, Explosion, Launch, Owner, SNARE_TIME};
use crate::character::Traits;
use crate::combat::{self, Blow, Fighter, Outcome, Stance, Target, Wants, FOE_CHARGE};
use crate::equipment::Equipment;
use crate::game::Play;
use crate::level::UNIT;
use crate::physics::{support, Body, Kind, Polygon, Solid, Vec2, STEP};
use crate::player::Player;
use crate::scene::Frame;
use crate::sentry::{self, Model, Turret};
use crate::errands::{Follow, Legs, Stride};
use crate::story::{Event, Talk};
use crate::waypoints::{clear, distance, Graph};
use std::collections::HashMap;
use std::rc::Rc;

/// BodyRemoveTime, dont les 2,5 dernières secondes en fondu.
const BODY_TIME: f32 = 10.0;
const FADE: f32 = 2.5;
/// Cible numéro 0 : le joueur. Les autres suivent, dans l'ordre du niveau.
const PLAYER: usize = 0;
/// CharacterClass : BaseMovementForce, Maxspeed_Running et Maxspeed_Walking.
const FORCE: f32 = 4465.0;
const RUN: f32 = 15.0;
const WALK: f32 = 7.0;
/// Il abandonne la poursuite au-delà (FocusLostDistance habituel).
const LOST: f32 = 50.0;
/// Une explosion s'entend de loin.
const BANG: f32 = 50.0;
/// AIThreatLevel : une arme qui fait moins de dégâts n'effraie pas un loup.
const THREAT: f32 = 7.0;

struct Foe<'a> {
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
    /// Quand il quitte le niveau (RemoveTime), et s'il l'a quitté pour de bon.
    leaves: Option<f32>,
    left: bool,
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
    /// Le joueur écoute quelqu'un : personne ne l'attaque.
    pub truce: bool,
    /// Nuages laissés par les petites bêtes tuées : effet et lieu.
    pub puffs: Vec<(&'static str, Vec2)>,
    /// Ce qu'entraînent les morts : personnage et événement.
    pub dirges: Vec<(i32, Event)>,
    /// Ceux qui viennent d'arriver où ils allaient, et ce que cela entraîne.
    pub arrivals: Vec<(i32, Event)>,
}

impl<'a> Crowd<'a> {
    pub fn new(hero: &'a Hero, npcs: &'a [Npc], hostile: bool, paths: Rc<Graph>) -> Self {
        let foes = npcs.iter().enumerate().map(|(i, npc)| {
            let mut foe = Foe::new(hero, npc, i);
            if npc.dormant {
                foe.looted = true;
                foe.fighter.retire();
            }
            foe
        });
        Crowd { hero, npcs, foes: foes.collect(), hostile, paths, truce: false, puffs: vec![], dirges: vec![], arrivals: vec![] }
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

    /// Sentinelles du joueur encore debout.
    pub fn followers(&self) -> usize {
        self.foes.iter().zip(self.npcs).filter(|(f, n)| n.summoned() && f.fighter.alive()).count()
    }

    /// Une sentinelle sort de son coffret, au sol sous `at`.
    pub fn deploy(&mut self, at: Vec2, facing_left: bool, solids: &[Solid]) -> bool {
        let Some(i) = self.npcs.iter().zip(&self.foes).position(|(n, f)| n.summoned() && !f.fighter.alive() && f.gone()) else { return false };
        let npc = &self.npcs[i];
        let floor = support(solids, at.0, at.1 - 1.0, at.1 + 20.0).unwrap_or(at.1);
        self.foes[i] = Foe { position: (at.0, floor - npc.spawn.size.1 / 2.0), facing_left, ..Foe::new(self.hero, npc, i) };
        // Une visite précédente a pu l'abîmer ; celle-ci est neuve.
        self.foes[i].fighter.health = npc.traits.health;
        true
    }

    /// Un pas de 1/60 s : chacun agit, puis les coups s'échangent avec le joueur.
    pub fn update(&mut self, solids: &[Solid], play: Option<&mut Play<'a>>) {
        let seen: Vec<Option<Vec2>> = match &play {
            Some(play) => (0..self.foes.len()).map(|i| self.foes[i].turret.as_ref().filter(|_| self.foes[i].fighter.alive() && !self.truce).and_then(|_| self.quarry(i, play, solids))).collect(),
            None => vec![None; self.foes.len()],
        };
        let truce = self.truce;
        let sense = play.as_ref().filter(|_| !truce).map(|play| Sense { hero: play.body.position, alive: play.fighter.alive(), noise: play.noise(), threat: play.gear.arms.damage >= THREAT, hostile: self.hostile });
        for (i, (foe, npc)) in self.foes.iter_mut().zip(self.npcs).enumerate() {
            if foe.beast.is_some() {
                foe.prowl(npc, self.hero, sense.as_ref(), &self.paths, solids);
                continue;
            }
            if foe.turret.is_some() {
                foe.stand(npc, self.hero, seen[i], solids);
                continue;
            }
            foe.heading = 0.0;
            let hero = play.as_ref().filter(|p| p.fighter.alive()).map(|p| p.body.position);
            if let Some(event) = foe.travel(npc, hero, truce, &self.paths, solids) {
                self.arrivals.push((npc.spawn.id, event));
            }
            let wants = match &play {
                _ if foe.errand.is_some() || foe.following => Wants::default(),
                Some(play) if !truce => foe.decide(npc, play, solids, self.hostile, i),
                _ => {
                    (foe.heading, foe.stride) = (0.0, Stride::Stay);
                    Wants::default()
                }
            };
            foe.step(npc, self.hero, wants, solids);
        }
        let Some(play) = play else { return };
        let player_limbs = play.limbs();
        for (i, (foe, npc)) in self.foes.iter_mut().zip(self.npcs).enumerate() {
            if npc.traits.team == play.team() || foe.gone() || truce {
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
                if let Some(hit) = combat::strike(&mut play.fighter, &play.gear.arms, center, left, speed, target) {
                    foe.struck(npc, hit.force);
                    if hit.outcome != Outcome::Pushed {
                        play.wear += 1.0;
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
                }
            }
        }
    }

    /// Note dans `memory` qui est mort, et l'état des autres.
    pub fn remember(&self, memory: &mut Memory) {
        for (foe, npc) in self.foes.iter().zip(self.npcs).filter(|(_, n)| !n.returns(memory.staying)) {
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
            if let Some(cloud) = foe.beast.as_ref().and_then(Beast::bursts) {
                puffs.push((cloud, foe.position));
                foe.fighter.retire();
            }
            let weapon = Some(foe.gear.classfile.clone()).filter(|c| !c.is_empty() && !npc.traits.keeps_weapon);
            Spill { at: foe.position, always: weapon.into_iter().chain(npc.traits.drops.clone()).collect(), ..npc.spill() }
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
            if foe.absent && here && !foe.left {
                *foe = Foe { said: std::mem::take(&mut foe.said), ..Foe::new(self.hero, npc, i) };
            } else if !foe.absent && !here && foe.fighter.alive() {
                foe.dismiss();
            }
            foe.tasks = part.errands.iter().enumerate().filter(|(_, e)| e.gate.open(holds)).filter_map(|(i, e)| Some((i, place(&e.goal)?))).collect();
            foe.leash = part.follows.iter().rev().find(|f| f.gate.open(holds)).cloned();
            let waits = |c: &Option<String>| c.as_deref().is_some_and(|c| !holds(c));
            foe.traits.untouchable = npc.traits.untouchable || waits(&part.untouchable);
            foe.traits.no_death = npc.traits.no_death || waits(&part.no_death);
            foe.hidden = waits(&part.hidden);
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
        let fit = foe.fighter.health / foe.fighter.max_health;
        let mood = |m: &String| if foe.errand.is_some() {
            m == "GOTO"
        } else if foe.angry {
            ["COMBAT", "FINDENEMY"].contains(&m.as_str())
        } else {
            *m == npc.spawn.mood || ["STATIONARY", "WANDER", "FOLLOW", "RETURN", "DANCING"].contains(&m.as_str())
        };
        npc.part.talks.iter().rev().find(|t| {
            let times = foe.said.get(&t.class).copied().unwrap_or(0);
            (t.most == 0 || times < t.most)
                && (calm || t.in_combat)
                && (!t.sells || self.sells(i) || !npc.look.gifts.is_empty())
                && (t.moods.is_empty() || t.moods.iter().any(mood))
                && (t.health.0..=t.health.1).contains(&fit)
                && t.gate.open(|c| holds(npc.spawn.id, c))
        })
    }

    /// Celui qui s'adresse de lui-même au joueur : identifiant, nom et dialogue.
    pub fn hails(&mut self, player: Vec2, solids: &[Solid], holds: impl Fn(i32, &str) -> bool) -> Option<(i32, &'a str, &'a Talk)> {
        let calm = self.calm(player);
        for i in 0..self.foes.len() {
            let Some(talk) = self.talk(i, calm, &holds) else { continue };
            let foe = &self.foes[i];
            let first = !foe.said.contains_key(&talk.class);
            if first && talk.forced.is_some_and(|d| distance(foe.position, player) < d) && (foe.leash.as_ref().is_some_and(|f| f.keen) || clear(solids, foe.position, player)) {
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
            let (s, c) = foe.fighter.angle().sin_cos();
            let way = if foe.facing_left { -1.0 } else { 1.0 };
            let velocity = (way * c * ammo.speed * charge, -s * ammo.speed * charge);
            out.push(Launch { owner: Owner::Foe(i), ammo, image, color: npc.color(), from, center: foe.position, velocity, ware: None });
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

    /// Un trait du joueur (ou, sans `friend`, de ses ennemis), de `from` à `to`, avant la fraction `limit` du trajet :
    /// qui est touché, où, avec quel effet, et son centre.
    pub fn shot(&mut self, from: Vec2, to: Vec2, limit: f32, harm: f32, ammo: &Ammo, friend: bool) -> Option<(usize, f32, Outcome, Vec2)> {
        let team = self.hero.traits().team;
        let mut best: Option<(usize, f32, bool)> = None;
        for (i, (foe, npc)) in self.foes.iter().zip(self.npcs).enumerate() {
            let near = (foe.position.0 - from.0).abs() < 15.0 && (foe.position.1 - from.1).abs() < 15.0;
            if !near || !foe.fighter.alive() || (npc.traits.team == team) == friend || foe.traits.untouchable {
                continue;
            }
            let limbs = foe.limbs(npc, self.hero);
            if let Some((t, limb)) = combat::pierced(&limbs, from, to).filter(|(t, _)| *t <= best.map_or(limit, |b| b.1)) {
                best = Some((i, t, limb.name == "head"));
            }
        }
        let (i, t, head) = best?;
        let (foe, npc) = (&mut self.foes[i], &self.npcs[i]);
        let blow = ammo.blow(harm, from, to, t, head);
        let outcome = combat::land(foe.target(i), &blow);
        foe.struck(npc, (blow.way.0 * 2000.0, 0.0));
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
            if !foe.fighter.alive() || Some(npc.traits.team) == team || foe.traits.untouchable {
                continue;
            }
            if let Some((blow, force)) = combat::blown(blast, at, foe.position, solids, direct == Some(i)) {
                combat::land(foe.target(i), &blow);
                foe.struck(npc, force);
            }
        }
    }

    pub fn draw(&self) -> Vec<Fixed> {
        let mut out = Vec::new();
        for (foe, npc) in self.foes.iter().zip(self.npcs).filter(|(f, _)| !f.hidden) {
            let alpha = foe.fighter.death.as_ref().map_or(1.0, |d| ((d.at + BODY_TIME - foe.fighter.time) / FADE).clamp(0.0, 1.0));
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

    /// Boucliers levés : centre en pixels, orientation, garde.
    pub fn shields(&self) -> Vec<((f32, f32), bool, combat::Guard)> {
        let raised = self.foes.iter().filter(|f| f.fighter.shield_up);
        raised.filter_map(|f| Some(((f.position.0 * UNIT, f.position.1 * UNIT), f.facing_left, f.gear.guard?))).collect()
    }

    /// (classe, santé, vivant, état d'un animal et sa place) de chacun, pour les vérifications.
    pub fn report(&self) -> Vec<(&str, f32, bool, String)> {
        self.foes.iter().zip(self.npcs).filter(|(f, n)| !f.absent && !(n.summoned() && f.gone())).map(|(f, n)| (n.spawn.class.as_str(), f.fighter.health, f.fighter.alive(), {
            let state = f.beast.as_ref().map(Beast::state).or(f.errand.map(|_| "en route")).or(f.following.then_some("suit")).or((f.stride != Stride::Stay).then_some("marche"));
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
        fighter.charge_speed = FOE_CHARGE;
        fighter.health = npc.health.unwrap_or(fighter.health);
        let facing_left = npc.spawn.facing_left;
        let mut stance = Stance { main: Frame { anim, k, poses: anim.world(k, &local) }, blend: None };
        let turret = (npc.look.kind == Nature::Sentry).then(|| {
            let (arms, ally) = (&npc.gear.arms, npc.summoned());
            let model = Model { rotation: npc.spawn.rotation, sight: npc.traits.sight, reach: arms.reach, pace: arms.throw_pace() * if ally { 1.0 } else { FOE_CHARGE }, nerve: npc.traits.nerve };
            let turret = Turret::new(model, npc.spawn.id);
            stance = turret.stance(&mut animation, moves, facing_left);
            turret
        });
        let mut traits = npc.traits.clone();
        // En attendant Crowd::heed : tout ce qui demande un déclencheur attend.
        traits.untouchable |= npc.part.untouchable.is_some();
        traits.no_death |= npc.part.no_death.is_some();
        Foe {
            legs: Legs::new(npc.spawn.id),
            tasks: vec![],
            errand: None,
            arrived: false,
            leash: None,
            following: false,
            up: false,
            brisk: true,
            stride: Stride::Stay,
            sailing: false,
            leaves: None,
            left: false,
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
            looted: false,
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

    /// Un pas d'animal. `sense` : ce qu'il perçoit du joueur, s'il y en a un.
    fn prowl(&mut self, npc: &Npc, hero: &'a Hero, sense: Option<&Sense>, paths: &Graph, solids: &[Solid]) {
        let Some(mut beast) = self.beast.take() else { return };
        if !self.gone() && !beast.asleep(self.position, sense) {
            self.wake(npc);
            let moves = hero.moves_of(npc);
            self.fighter.burn(&npc.traits, self.facing_left, false);
            self.fighter.act(Wants::default(), &self.gear.arms, "", false, &self.animation);
            if let Some(body) = &mut self.body {
                if self.fighter.alive() {
                    beast.hobbled = self.fighter.snared();
                    self.ground = beast.live(body, self.ground, &mut self.facing_left, self.traits.attacks_within, sense, paths, solids, moves);
                } else {
                    body.friction = 4.0;
                    self.ground = footing(&body.step(solids, STEP));
                }
                self.position = body.position;
                self.stance = beast.animate(&mut self.animation, moves, body, self.ground, self.facing_left, self.fighter.alive());
            }
            if beast.bites {
                let speed = self.body.as_ref().map_or(0.0, |b| b.velocity.0.abs());
                self.fighter.bite(&self.gear.arms, speed);
            }
            self.angry = beast.hunting();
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
        let lying = matches!(npc.spawn.state.as_str(), "ONCHAIR" | "DEAD" | "GROUND");
        if !self.fighter.alive() || self.hidden && self.tasks.is_empty() || self.acting.is_some() || truce {
            return None;
        }
        let at = self.position;
        let fit = self.fighter.health / self.fighter.max_health;
        let current = self.errand;
        let near = |(x, y): Vec2| hero.is_some_and(|h| (h.0 - at.0).abs() <= x && (h.1 - at.1).abs() <= y);
        let moods = |list: &[String]| list.iter().any(|m| match m.as_str() {
            "COMBAT" | "FINDENEMY" => self.angry,
            "GOTO" => current.is_some(),
            _ => !self.angry,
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
            self.stride = self.legs.toward(at, grounded, slow, goal, paths, solids);
            // Hors de vue et coincé, il y est : l'histoire ne doit pas l'attendre.
            if self.legs.stuck() > 0.9 && hero.is_none_or(|h| distance(h, at) > 70.0 && distance(h, goal) > 70.0) {
                self.stride = Stride::Climb(goal);
            }
            return None;
        }
        if self.angry {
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
                self.stride = self.legs.toward(at, grounded, slow, hero, paths, solids);
            } else if (hero.0 - at.0).abs() > 1.0 {
                self.facing_left = hero.0 < at.0;
            }
        } else if npc.spawn.mood.starts_with("WANDER") && !lying && npc.spawn.state != "SITTING" && far < 90.0 {
            self.brisk = npc.spawn.mood != "WANDER";
            self.stride = self.legs.wander(at, paths);
        }
        None
    }

    /// De quoi lui porter un coup qui ne vise pas d'os précis.
    fn target<'t>(&'t mut self, i: usize) -> Target<'t, 'a> {
        let (center, facing_left) = (self.position, self.facing_left);
        Target { id: i + 1, fighter: &mut self.fighter, guard: self.gear.guard.as_mut(), traits: &self.traits, limbs: &[], center, facing_left, player: false }
    }

    /// Il quitte la scène : ni mort, ni butin.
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
        self.fighter.death.as_ref().is_some_and(|d| self.fighter.time > d.at + BODY_TIME)
    }

    /// IA de combat minimale : il approche à pied, fait face, pare et frappe à portée.
    /// Sauts, échelles, fuite et appels à l'aide d'AI.cs ne sont pas portés.
    fn decide(&mut self, npc: &Npc, play: &Play, solids: &[Solid], hostile: bool, index: usize) -> Wants {
        // AIState.SCARED : en feu, il s'enfuit sans plus se battre.
        if self.fighter.burning().is_some() && self.fighter.alive() && !npc.traits.fearless {
            let away = if self.position.0 < play.body.position.0 { -1.0 } else { 1.0 };
            if let Some(way) = [away, -away].into_iter().find(|w| self.open_way(npc, *w, solids)) {
                (self.heading, self.facing_left) = (way, way < 0.0);
            }
            return Wants::default();
        }
        if self.gear.arms.hands || npc.traits.team == play.team() || !self.fighter.alive() || !play.fighter.alive() {
            return Wants::default();
        }
        let to = play.body.position;
        let (dx, dy) = (to.0 - self.position.0, to.1 - self.position.1);
        let distance = dx.hypot(dy);
        if !self.angry {
            let sight = if hostile { Some(50.0) } else { self.traits.attacks_within };
            let wall = |s: &Solid| s.kind == Kind::Plain && s.shape.crossed(self.position, to);
            self.angry = sight.is_some_and(|d| distance < d) && !solids.iter().any(wall);
            self.next_attack = self.fighter.time + 0.5;
        }
        if !self.angry {
            return Wants::default();
        }
        (self.stride, self.heading) = (Stride::Stay, 0.0);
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
            return Wants { throw, aim: Some(ammo.aim(self.position, to)), hold: self.fighter.charge < 1.0, ..Wants::default() };
        }
        if distance < LOST && dy.abs() < 15.0 && (far || close) {
            let way = if (dx < 0.0) == far { -1.0 } else { 1.0 };
            if self.open_way(npc, way, solids) {
                self.heading = way;
            }
        }
        // Human.cs : il pare quand le joueur charge ou frappe.
        let shield = near && self.gear.guard.is_some() && (play.fighter.charge > 0.05 || play.fighter.striking);
        let attack = near && !shield && self.next_attack < self.fighter.time;
        if attack {
            // Un rythme propre à chacun, sans hasard.
            self.next_attack = self.fighter.time + 1.4 + (index % 4) as f32 * 0.25;
        }
        Wants { attack, shield, ..Wants::default() }
    }

    /// Ni mur devant, ni vide.
    fn open_way(&self, npc: &Npc, way: f32, solids: &[Solid]) -> bool {
        let ahead = (self.position.0 + way * 3.0, self.position.1);
        let feet = (ahead.0, ahead.1 + npc.spawn.size.1 / 2.0 + 3.0);
        let wall = solids.iter().any(|s| s.kind == Kind::Plain && s.shape.crossed(self.position, ahead));
        !wall && solids.iter().any(|s| s.shape.crossed(ahead, feet))
    }

    /// Les pieds au sol ; sans corps physique, il n'a pas bougé de sa place.
    fn grounded(&self) -> bool {
        self.body.is_none() || self.ground.is_some()
    }

    fn step(&mut self, npc: &Npc, hero: &'a Hero, wants: Wants, solids: &[Solid]) {
        if self.gone() {
            return;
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
                (body.velocity, self.sailing, self.ground) = (velocity, true, None);
                self.facing_left = velocity.0 < 0.0;
            }
            (Stride::Climb(to), Some(body)) => {
                if (to.0 - body.position.0).abs() > 0.05 {
                    self.facing_left = to.0 < body.position.0;
                }
                let flat = (to.1 - body.position.1).abs() < (to.0 - body.position.0).abs();
                gait = hero.animation(if flat { "walk" } else { "climb" });
                (body.position, body.velocity, self.position, self.ground) = (to, (0.0, 0.0), to, Some((1.0, 0.0)));
            }
            _ => {}
        }
        if self.heading != 0.0 && self.body.is_none() {
            self.wake(npc);
        }
        let climbs = matches!(self.stride, Stride::Climb(_));
        if let Some(body) = self.body.as_mut().filter(|_| !climbs) {
            body.intent.airborne = self.sailing;
            let backing = (self.heading < 0.0) != self.facing_left;
            let limit = if self.fighter.busy() || self.fighter.snared() || backing || !self.brisk { WALK } else { RUN * 0.8 };
            if let Some((tx, ty)) = self.ground.filter(|_| self.heading != 0.0 && body.velocity.0 * self.heading < limit) {
                let force = FORCE * self.heading;
                body.force = (body.force.0 + force * tx, body.force.1 + force * ty);
            }
            let touches = body.step(solids, STEP);
            self.position = body.position;
            self.ground = touches.iter().find(|t| t.normal.1 < -0.3).map(|t| (-t.normal.1, t.normal.0));
            self.sailing &= self.ground.is_none();
            if self.sailing {
                gait = hero.animation(if body.velocity.1 < 0.0 { "jump-up" } else { "jump-down" });
            }
            let speed = body.velocity.0.abs();
            if self.heading != 0.0 && speed > 0.5 {
                (gait, pace) = if speed > 8.0 { (hero.animation("run"), speed / RUN) } else { (hero.moves().styled("walk", &self.gear.style), speed / WALK) };
            }
        }
        if let Some(fall) = self.fighter.choose_fall(self.position, self.facing_left, solids) {
            if let Some(fall) = hero.animation(fall) {
                self.animation.transition_to(fall, 0.1);
            }
        } else if let Some((pose, _)) = self.pose.filter(|p| p.1 > self.fighter.time) {
            self.animation.transition_to(pose, 0.05);
        } else if let Some(acting) = self.acting.filter(|_| gait.is_none()) {
            self.animation.transition_to(acting, 0.15);
        } else if self.angry || self.up {
            // Il se lève s'il était assis.
            if let Some(rest) = gait.or_else(|| self.gear.idle(hero.moves())) {
                self.animation.transition_to(rest, 0.2);
            }
        }
        if self.gear.guard.is_some_and(|g| g.strength <= 0.0) {
            self.gear.drop_shield();
        }
        self.fighter.burn(&npc.traits, self.facing_left, false);
        self.fighter.act(wants, &self.gear.arms, self.gear.moveset(), self.gear.guard.is_some(), &self.animation);
        self.stance = self.fighter.advance(&mut self.animation, pace, &self.gear.arms);
        let limbs = self.limbs(npc, hero);
        self.fighter.aim(&limbs, &self.gear.arms, self.position, solids);
    }

    fn limbs(&self, npc: &Npc, hero: &Hero) -> Vec<Limb<'a>> {
        let mut limbs = actors::limbs(hero.assets_of(npc), &npc.look, &self.stance, self.position, self.facing_left);
        if matches!(npc.look.kind, Nature::Bird | Nature::Vermin) {
            // NoBones : c'est le corps entier que l'on touche (hit_box en garde la moitié).
            let (w, h) = npc.spawn.size;
            limbs.push(Limb { name: "body", center: self.position, rotation: 0.0, size: (w * 2.0, h * 2.0), scale: 1.0, mirrored: false });
        }
        limbs
    }

    /// Un coup reçu : il réplique s'il est armé, et le choc le déplace.
    fn struck(&mut self, npc: &Npc, force: Vec2) {
        if self.turret.is_some() {
            return;
        }
        if let Some(beast) = &mut self.beast {
            beast.startle();
        } else if !self.angry {
            self.angry = true;
            self.next_attack = self.fighter.time + 0.5;
        }
        self.wake(npc);
        if let Some(body) = &mut self.body {
            body.force = (body.force.0 + force.0, body.force.1 + force.1);
        }
    }

    fn wake(&mut self, npc: &Npc) {
        if self.body.is_none() {
            let (w, h) = npc.spawn.size;
            let density = if npc.look.kind.beast() { npc.traits.wild.density / 2.0 } else { 0.25 };
            self.body = Body::character(self.position, w, h, density);
        }
    }
}
