//! La musique du jeu (Soundtrack.cs) : un morceau par lieu, qui cède la place à celui d'un événement, et que le combat anime.
use crate::level::map_field;
use crate::sound::Desk;

/// Ce que Singleplayer.xml dit de la musique d'un niveau.
#[derive(Clone, Default, Debug)]
pub struct Score {
    cue: Option<String>,
    /// MusicCue2, et les déclencheurs qui l'appellent ou l'écartent.
    second: Option<String>,
    when: Option<String>,
    unless: Option<String>,
    /// CombatTracks : un morceau de combat couvre celui du lieu.
    tracks: bool,
    /// CombatArea : le combat ajoute des pistes au morceau du lieu.
    area: bool,
}

impl Score {
    pub fn read(maps: &str, name: &str) -> Score {
        let field = |tag| map_field(maps, name, tag).filter(|t| !t.is_empty());
        let on = |tag| field(tag).as_deref() == Some("true");
        Score { cue: field("MusicCue"), second: field("MusicCue2"), when: field("MusicCue2IsTriggered"), unless: field("MusicCue2IsNotTriggered"), tracks: on("CombatTracks"), area: on("CombatArea") }
    }
}

/// Ce qui se passe à cet instant.
#[derive(Default)]
pub struct Mood<'a> {
    /// Niveau, en minuscules.
    pub level: &'a str,
    pub dead: bool,
    /// DivineRise.
    pub rising: bool,
    /// TriggeredMusic, et VictoryMusicTime.
    pub tuned: Option<&'a str>,
    pub victory: bool,
    /// CombatAttackers : on s'en prend au joueur ; l'un d'eux le voit.
    pub hunted: bool,
    pub seen: bool,
    /// On se bat tout près, avec lui ou non.
    pub brawl: bool,
    /// IntenseCombatMusic, ou peu de santé.
    pub intense: bool,
    /// À bout de forces : on n'entend plus que son cœur.
    pub dying: bool,
    /// Le joueur est un cerf.
    pub deer: bool,
    /// Hades-phlegethon : de combien le feu est plus bas que lui.
    pub lava: Option<f32>,
}

/// Un morceau en cours.
#[derive(Default)]
struct Tune {
    name: String,
    live: Option<u64>,
}

impl Tune {
    /// UseCue : change de morceau en fondu, ou reprend celui qui vient de finir.
    fn play(&mut self, desk: &mut Desk, name: &str, fade: (f32, f32)) {
        if self.name == name && self.live.is_none_or(|id| desk.playing(id)) {
            return;
        }
        let again = self.name == name;
        if let Some(old) = self.live.take().filter(|_| !again) {
            desk.fade_out(old, fade.1);
        }
        self.name = name.to_string();
        self.live = desk.tune(name, if again { 0.0 } else { fade.0 });
    }
}

#[derive(Default)]
pub struct Soundtrack {
    main: Tune,
    combat: Tune,
    /// CombatIntensity et CombatLargeIntensity.
    heat: f32,
    blaze: f32,
    /// CombatLevel : la musique de combat baisse quand ils perdent le joueur de vue.
    level: f32,
    seen: bool,
    /// Depuis quand le combat est fini.
    calm: f32,
}

/// Fondus des catégories Music et Music_Combat, en secondes.
const FADE: (f32, f32) = (1.5, 1.5);
const COMBAT_FADE: (f32, f32) = (3.5, 5.5);

impl Soundtrack {
    /// La musique de l'accueil, hors de toute partie.
    pub fn home(&mut self, desk: &mut Desk, name: &str) {
        self.combat.play(desk, "Combat_Silence", COMBAT_FADE);
        self.main.play(desk, name, FADE);
    }

    /// Un pas de 1/60 s.
    pub fn step(&mut self, desk: &mut Desk, score: &Score, mood: &Mood, holds: impl Fn(&str) -> bool) {
        let second = score.second.as_deref().filter(|_| score.when.as_deref().is_none_or(&holds) && !score.unless.as_deref().is_some_and(&holds));
        let place = score.cue.as_deref().unwrap_or("Default");
        let mut fights = false;
        // Ce que le combat gagne et perd à chaque pas.
        let (mut rise, mut fall) = (0.01, 0.001);
        let text = if mood.dead {
            "Defeat"
        } else if mood.rising {
            "Silence"
        } else if let Some(tuned) = mood.tuned.filter(|t| !t.is_empty()) {
            tuned
        } else if mood.victory {
            "Victory"
        } else {
            self.seen |= mood.seen;
            if score.tracks && mood.hunted && self.seen {
                (fights, rise) = (true, 0.005);
                self.level = (self.level + if mood.seen { 0.005 } else { -0.001 }).clamp(0.1, 1.0);
            }
            second.unwrap_or(place)
        };
        self.seen &= mood.hunted;
        if score.area {
            let hades = matches!(mood.level, "hades-acheron" | "hades-cocytus");
            (rise, fall) = if hades { (0.01, 0.01) } else { (0.005, 0.001) };
            fights = mood.brawl;
        }
        let grove = mood.level == "forest-grove";
        if grove {
            (rise, fall, fights) = (0.01, 0.01, mood.deer);
        }
        self.heat = (self.heat + if fights { rise } else { -fall }).clamp(0.0, 1.0);
        if grove {
            desk.set("Track2IncreaseVolume", 1.0 - self.heat);
            desk.set("Track1DecreaseVolume", 1.0 - self.heat);
        } else if let Some(below) = mood.lava {
            desk.set("Track2IncreaseVolume", (1.0 - below / 200.0).max(0.0));
            desk.set("Track1DecreaseVolume", 0.0);
        } else if score.tracks {
            desk.set("Track1DecreaseVolume", self.heat);
        } else {
            desk.set("Track2IncreaseVolume", self.heat);
            desk.set("Track1DecreaseVolume", 0.0);
            desk.set("GazeOfAres_Battle", self.heat);
            let more = mood.intense && self.heat > 0.75;
            self.blaze = (self.blaze + if more { 0.1 } else { -0.1 }).clamp(0.0, 1.0);
            desk.set("GazeOfAres_LargeBattle", self.blaze);
        }
        self.calm = if fights { 0.0 } else { self.calm + crate::physics::STEP };
        if Some(text) != score.cue.as_deref() {
            self.combat.play(desk, "Combat_Silence", COMBAT_FADE);
        } else if fights && score.tracks {
            self.combat.play(desk, "Combat", COMBAT_FADE);
        } else if self.calm > 5.0 || self.combat.name.is_empty() {
            self.combat.play(desk, "Combat_Silence", COMBAT_FADE);
        }
        self.main.play(desk, text, FADE);
        let loud = if mood.dying { 0.0 } else { 1.0 };
        desk.music = (loud, loud * self.level.max(0.1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desk() -> Desk {
        let mut desk = Desk::load(std::path::Path::new("/nulle-part"), None, 1);
        desk.log = Some(vec![]);
        desk
    }

    #[test]
    fn le_lieu_puis_l_evenement() {
        let maps = "<Map><FileName>Apollo</FileName><MusicCue>Silence</MusicCue><MusicCue2>TrojanShores</MusicCue2><MusicCue2IsTriggered>vu</MusicCue2IsTriggered></Map>";
        let (score, mut track, mut desk) = (Score::read(maps, "Apollo"), Soundtrack::default(), desk());
        track.step(&mut desk, &score, &Mood::default(), |_| false);
        assert_eq!((track.main.name.as_str(), track.combat.name.as_str()), ("Silence", "Combat_Silence"));
        track.step(&mut desk, &score, &Mood::default(), |w| w == "vu");
        assert_eq!(track.main.name, "TrojanShores");
        track.step(&mut desk, &score, &Mood { tuned: Some("ApolloFight"), victory: true, ..Mood::default() }, |_| true);
        assert_eq!(track.main.name, "ApolloFight");
        track.step(&mut desk, &score, &Mood { dead: true, tuned: Some("ApolloFight"), ..Mood::default() }, |_| true);
        assert_eq!(track.main.name, "Defeat");
    }

    #[test]
    fn le_combat_monte_et_retombe() {
        let score = Score { cue: Some("Hub".into()), tracks: true, ..Score::default() };
        let (mut track, mut desk) = (Soundtrack::default(), desk());
        let hunt = Mood { hunted: true, seen: true, ..Mood::default() };
        (0..300).for_each(|_| track.step(&mut desk, &score, &hunt, |_| false));
        assert_eq!((track.heat, track.combat.name.as_str()), (1.0, "Combat"));
        (0..290).for_each(|_| track.step(&mut desk, &score, &Mood::default(), |_| false));
        assert_eq!(track.combat.name, "Combat");
        (0..20).for_each(|_| track.step(&mut desk, &score, &Mood::default(), |_| false));
        assert_eq!(track.combat.name, "Combat_Silence");
        assert!(track.heat < 0.75);
    }
}
