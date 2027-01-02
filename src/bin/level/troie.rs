//! Bonus : Achille et Hector (Iliade, chant XXII). Hector fuit trois fois autour des murailles ; Athéna, sous les traits de
//! Déiphobe, le décide à combattre, puis l'abandonne et rend sa lance à Achille.
//! Le niveau, les fiches et les dialogues sont dans le dossier Bonus ; Bonus/troie.py dessine le décor et le niveau.
use super::{Keep, Scene};
use xnb2png::crowd::Crowd;
use xnb2png::game::Play;
use xnb2png::noise;
use xnb2png::physics::{Vec2, STEP};

const HECTOR: &str = "troie\\hector";
/// Le même, la lance perdue : il ne lui reste que son glaive.
const SWORD: &str = "troie\\hector-glaive";
const DEIPHOBUS: &str = "troie\\deiphobe";
/// Le décor se répète au bout d'un tour : passer `END` ramène d'autant en arrière, sans que rien ne se voie.
/// Les mêmes nombres sont dans troie.py.
const START: f32 = 100.0;
const LAP: f32 = 300.0;
const END: f32 = START + LAP;
/// Il y a trois tours à faire.
const LAPS: i32 = 3;
/// Où Hector s'arrête, devant les deux sources.
const SPRINGS: Vec2 = (250.0, -54.0);
/// Hector se tient à cette distance tant qu'on le poursuit.
const AHEAD: f32 = 20.0;
/// On voit plus large pendant la course.
const WIDE: f32 = 0.85;

#[derive(Default)]
pub struct Troie {
    laps: i32,
    /// La déesse est apparue, puis partie.
    disguised: bool,
    gone: bool,
    armed: bool,
    returned: bool,
    /// Secondes depuis la mort d'Hector, et rang de la dernière phrase dite.
    after: Option<f32>,
    told: usize,
    /// Tout est dit : on rentre à l'accueil.
    pub over: bool,
}

/// La fin : ce qu'on lit une fois Hector à terre, selon le choix du joueur, et quand.
const RANSOM: [(f32, &str); 3] = [
    (2.0, "Achilles looks at the dead man, and sees his own father's grief. | Achille regarde le mort, et y voit le deuil de son propre père."),
    (9.0, "That night old Priam comes alone to the camp, and kisses the hands that killed his son. | Cette nuit-là, le vieux Priam vient seul au camp, et baise les mains qui ont tué son fils."),
    (17.0, "Such were the funeral rites of Hector, tamer of horses. | Ainsi furent célébrées les funérailles d'Hector, dompteur de chevaux."),
];
const WRATH: [(f32, &str); 3] = [
    (2.0, "Three times around the walls the chariot drags the son of Priam, and all Troy cries out. | Trois fois autour des murailles, le char traîne le fils de Priam, et tout Ilion pousse un cri."),
    (9.0, "But the gods keep the body from harm, and send the old king to beg for it. | Mais les dieux préservent le corps, et envoient le vieux roi le réclamer."),
    (17.0, "Achilles yields at last. He knows that his own death is near. | Achille cède enfin. Il sait que sa propre mort est proche."),
];
const CLOSE: f32 = 25.0;

impl Scene {
    pub(super) fn stage_troie<'a>(&mut self, play: &mut Play<'a>, crowd: Option<&mut Crowd<'a>>, keep: &mut Keep) {
        let Some(crowd) = crowd else { return };
        let knows = |word: &str| self.story.holds(&keep.saga, None, word);
        let [chase, truce, duel, betrayed, sword, dead, ransom] = ["course", "treve", "duel", "trompe", "glaive", "HectorMeurt", "rendu"].map(knows);
        let zoom = if chase && !truce { WIDE } else { 1.0 };
        self.zoom += (zoom - self.zoom) * 0.02;
        if chase && !truce {
            crowd.ward(HECTOR, true);
            self.lap(play, crowd, keep);
        } else if truce && !duel {
            crowd.haste(HECTOR, Some(30.0));
            crowd.ward(HECTOR, true);
        }
        if duel && !self.troie.gone {
            crowd.ward(HECTOR, false);
            crowd.haste(HECTOR, None);
        }
        // La lice se ferme autour des sources.
        for tag in ["lice1", "lice2"] {
            self.level.pane(tag, duel && !dead);
        }
        // Il ne dépasse pas Hector pendant que celui-ci s'arrête.
        self.level.pane("halte", truce && !duel);
        let arrived = crowd.vitals(HECTOR).is_some_and(|(at, ..)| (at.0 - SPRINGS.0).abs() < 8.0);
        if truce && arrived && !self.troie.disguised {
            self.troie.disguised = true;
            let at = (SPRINGS.0 + 9.0, SPRINGS.1);
            self.particles.trigger("divine-burst", at, None);
            noise::cue("FX_TurnGiant", at);
            crowd.summon(DEIPHOBUS, at);
            crowd.whose(DEIPHOBUS).into_iter().for_each(|who| crowd.look(who, true));
            self.story.add(&mut keep.saga, "deiphobe");
        }
        if self.troie.disguised && !self.troie.gone {
            crowd.ward(DEIPHOBUS, true);
        }
        if betrayed && !self.troie.gone {
            self.troie.gone = true;
            if let Some((at, ..)) = crowd.vitals(DEIPHOBUS) {
                self.particles.trigger("divine-burst", at, None);
                noise::cue("FX_TurnGiant", at);
            }
            crowd.swap(DEIPHOBUS, None);
        }
        if sword && !self.troie.armed {
            self.troie.armed = true;
            crowd.morph(HECTOR, SWORD);
            // Son dernier combat : il y va avec la moitié de ses forces, même si le coup l'avait laissé plus bas.
            if let Some((_, health, most)) = crowd.vitals(SWORD) {
                crowd.mend(SWORD, most / 2.0 - health);
            }
        }
        if duel && self.redress && !std::mem::replace(&mut self.troie.returned, true) {
            self.announce("Athena gives Achilles back his spear. | Athéna rend sa lance à Achille.".to_string());
        }
        if dead {
            let time = self.troie.after.map_or(0.0, |t| t + STEP);
            if self.troie.after.is_none() {
                crowd.slay_all(SWORD);
            }
            self.troie.after = Some(time);
            let tale = if ransom { &RANSOM } else { &WRATH };
            if let Some((_, text)) = tale.get(self.troie.told).filter(|(when, _)| time > *when) {
                self.troie.told += 1;
                self.say(text);
            }
            self.shade = ((time - CLOSE + 2.0) / 2.0).clamp(0.0, 1.0);
            if time > CLOSE {
                self.troie.over = true;
            }
        }
    }

    /// La poursuite : Hector garde son avance, et l'attend s'il le faut. Au bout du tour, tout le monde revient au début.
    fn lap(&mut self, play: &mut Play, crowd: &mut Crowd, keep: &mut Keep) {
        let Some((at, ..)) = crowd.vitals(HECTOR) else { return };
        let gap = at.0 - play.body.position.0;
        let chased = play.body.velocity.0.max(0.0);
        // Il ne se laisse pas rejoindre, et ne sème jamais personne.
        crowd.haste(HECTOR, Some(match gap {
            g if g < AHEAD => (chased + 8.0).max(20.0),
            g if g < AHEAD * 1.5 => chased.max(14.0),
            _ => (chased * 0.8).max(8.0),
        }));
        let turn = if play.body.position.0 > END { -1 } else if play.body.position.0 < START - 50.0 && self.troie.laps > 0 { 1 } else { return };
        let shift = turn as f32 * LAP;
        play.body.position.0 += shift;
        crowd.nudge(HECTOR, shift);
        self.shots.shift(shift);
        self.troie.laps -= turn;
        if turn > 0 {
            return;
        }
        match self.troie.laps {
            LAPS => {
                self.story.add(&mut keep.saga, "treve");
                // Mourir dans le duel ne fait pas courir de nouveau.
                self.autosave = true;
            }
            1 => self.say("Once around the walls. | Un tour des murailles."),
            _ => self.say("Twice around the walls. The gods are watching. | Deux tours des murailles. Les dieux regardent."),
        }
    }
}
