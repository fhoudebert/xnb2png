//! Scénario des Enfers (Hades.cs) : la barque, l'Achéron, le Cocyte, le Phlégéthon, le Léthé et la demeure d'Hadès.
use super::{Keep, Scene};
use xnb2png::crowd::Crowd;
use xnb2png::doors::Leads;
use xnb2png::game::Play;
use xnb2png::level::UNIT;
use xnb2png::physics::{Vec2, STEP};

/// Ce que le scénario retient tant que l'on reste dans le niveau.
#[derive(Default)]
pub struct Styx {
    /// Vitesse de la barque.
    speed: f32,
    /// Quand le fleuve blessera de nouveau.
    sting: f32,
    ended: bool,
}

/// Où mène chaque traversée : niveau, et mot retenu une fois sur l'autre rive.
const RIVERS: [(&str, &str); 3] = [("hades-acheron", "cross-acheron"), ("hades-cocytus", "cross-cocytus"), ("hades-phlegethon", "cross-phlegethon")];

/// « LetheAttempts > 5 ».
const HINT: &str = "Remember the animals that are carved on the wall. Proceed through the one that is missing";

impl Scene {
    /// Arrivée dans un fleuve : du côté où l'on en est. Au Léthé, devant la porte de la salle.
    pub(super) fn ford(&mut self, last: &str, door: &str, keep: &Keep) {
        let name = self.name.to_lowercase();
        let at = if name == "hades-lethe" {
            for room in 1..=3 {
                self.level.shuffle(room, &mut self.dice);
            }
            // Les portes d'arrivée, scellées, ne sont pas chargées : seule leur place compte.
            let place = match door {
                _ if !last.eq_ignore_ascii_case("hades-lethe") => "firstdoor",
                "2" => "64466590",
                "3" => "36904447",
                _ => "firstdoor",
            };
            self.level.place(place).map(|(x, y)| (x * UNIT, y * UNIT))
        } else if let Some((_, word)) = RIVERS.iter().find(|r| r.0 == name).filter(|_| !last.is_empty()) {
            let side = if self.story.holds(&keep.saga, None, word) { "1" } else { "0" };
            let portal = self.level.portals.iter().find(|p| p.door_id == side && matches!(&p.leads, Leads::Level(to) if to.eq_ignore_ascii_case(last)));
            portal.map(|p| p.position)
        } else {
            None
        };
        if let (Some(hero), Some(at)) = (&mut self.hero, at) {
            (hero.spawn.position, hero.placed) = (at, true);
        }
    }

    pub(super) fn stage_hades(&mut self, name: &str, play: &mut Play, mut crowd: Option<&mut Crowd>, keep: &mut Keep) {
        let knows = |scene: &Scene, keep: &Keep, word: &str| scene.story.holds(&keep.saga, None, word);
        let here = play.body.position;
        let traits = play.target().0.clone();
        let left = play.facing_left();
        match name {
            "hades" => {
                if knows(self, keep, "lethe-door") {
                    self.level.bar("leth-door");
                }
                if !knows(self, keep, "Hades_Disabled") && self.sail(crowd, 397.0, 2.0, 0.05) {
                    self.story.add(&mut keep.saga, "Hades_Disabled");
                }
            }
            "hades-acheron" => {
                if self.since <= STEP * 1.5 {
                    play.fighter.health = play.fighter.health.max(play.fighter.max_health);
                }
                let foot = |at: Vec2, h: f32| (at.0, at.1 + h / 2.0);
                let mut feet = crowd.as_ref().map_or_else(Vec::new, |c| c.feet());
                if play.fighter.alive() && play.grounded() {
                    feet.push(foot(here, play.size().1));
                }
                // Il faut tenir la balance jusqu'à ce que la porte soit en haut ; lâchée, elle redescend.
                for n in 1..=4 {
                    let (door, twin, word) = (format!("door{n}"), format!("door{n}b"), format!("door{n}open"));
                    let open = knows(self, keep, &word);
                    let held = self.level.weighs(&format!("s{n}"), &feet);
                    let pace = if open && self.since < 0.1 { f32::MAX } else if open || held { if n == 1 { 0.025 } else { 0.01 } } else { -0.01 };
                    if self.level.hoist(&door, pace) {
                        self.level.hoist(&twin, if self.since < 0.1 { f32::MAX } else { 0.2 });
                        if !open {
                            self.story.add(&mut keep.saga, &word);
                            if let Some(crowd) = crowd.as_deref_mut().filter(|_| n > 1) {
                                crowd.crumble(Some(&format!("sk{}", n - 1)));
                            }
                        }
                    }
                }
            }
            "hades-cocytus" => {
                if here.1 > -642.0 && self.styx.sting <= self.since {
                    play.fighter.sear(5.0, &traits, false, left);
                }
                if self.styx.sting <= self.since {
                    self.styx.sting = self.since + 0.5;
                }
                if knows(self, keep, "start") {
                    let x = self.level.rig_mut("boat").map_or(0.0, |b| b.at.0);
                    for who in crowd.as_ref().map_or_else(Vec::new, |c| c.astern(x)) {
                        if !self.story.holds(&keep.saga, Some(who), "astern") {
                            self.story.brief(who, "astern");
                            self.heeded = self.story.turn.wrapping_sub(1);
                        }
                    }
                    self.sail(crowd, 1420.0, 7.5, 0.5);
                } else {
                    self.sail(crowd, 0.0, 0.0, 0.0);
                }
            }
            "hades-lethe" if self.since <= STEP * 1.5 => {
                keep.lethe += 1;
                if keep.lethe > 5 {
                    self.announce(HINT.to_string());
                }
            }
            "hades-phlegethon" if knows(self, keep, "start") => self.burn(play, crowd, keep),
            "hades-house" => self.frozen = knows(self, keep, "per3") && !knows(self, keep, "RescuedPersephone"),
            _ => {}
        }
    }

    /// Le feu monte derrière le joueur, d'autant plus vite qu'il est loin.
    fn burn(&mut self, play: &mut Play, crowd: Option<&mut Crowd>, keep: &mut Keep) {
        self.level.bar("startdoor");
        let ended = self.story.holds(&keep.saga, None, "end");
        let y = play.body.position.1;
        let Some(fire) = self.level.rig_mut("FireMover") else { return };
        if ended {
            if fire.at.1 < -650.0 {
                fire.at.1 += 0.2;
            }
        } else {
            let gap = fire.at.1 - y;
            let rise = if gap < 0.0 { 0.0 } else if gap > 20.0 { (gap / 300.0).max(0.065) } else { 0.065 };
            if fire.at.1 > -885.0 {
                fire.at.1 -= rise;
            }
        }
        let top = fire.at.1 - 1.0;
        if ended && !std::mem::replace(&mut self.styx.ended, true) {
            self.level.bar("lastdoor");
            if let Some(crowd) = crowd {
                crowd.crumble(None);
            }
        }
        if self.styx.sting <= self.since {
            self.styx.sting = self.since + 0.5;
            if play.fighter.alive() && y + play.size().1 / 2.0 > top {
                let harm = ((play.fighter.health + play.fighter.armor) * 0.17).max(10.0);
                let (traits, left) = (play.target().0.clone(), play.facing_left());
                play.fighter.sear(harm, &traits, true, left);
                play.fighter.ignite(1.0);
            }
        }
    }

    /// La barque accélère jusqu'à `most`, puis ralentit passé `goal`. Vrai une fois arrivée.
    fn sail(&mut self, crowd: Option<&mut Crowd>, goal: f32, most: f32, pull: f32) -> bool {
        let Some(boat) = self.level.rig_mut("boat") else { return false };
        let there = boat.at.0 >= goal;
        self.styx.speed = if there { (self.styx.speed - pull).max(0.0) } else { (self.styx.speed + pull).min(most) };
        boat.at.0 += self.styx.speed * STEP;
        let at = boat.at;
        // Ses passagers quittent leur pose et se tiennent sur le pont.
        if let Some(crowd) = crowd.filter(|_| self.since < 1.0) {
            crowd.settle(at, (30.0, 14.0));
        }
        there
    }
}
