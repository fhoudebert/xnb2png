//! Paroles et petits bruits lancés au passage (GestureType, et le choix qu'en fait AI.cs).
use crate::errands::{says, words};
use crate::level::{child, number as value, text as word};
use crate::physics::Vec2;
use crate::story::Gate;
use roxmltree::Node;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Un geste, une parole ou un cri (GestureType.cs).
#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    /// Deux fiches qui héritent du même geste partagent son repos (GlobalNextUse).
    pub key: u64,
    pub gate: Gate,
    /// AIState où il vient ; vide : tous.
    pub states: Vec<String>,
    /// AIType de celui qu'il regarde.
    pub focus: Option<String>,
    pub near: f32,
    pub animation: Option<String>,
    pub text: String,
    pub sound: String,
    /// DialogSound et CharacterSound.
    pub dialog: bool,
    pub vocal: bool,
    /// NextGesture et NextGestureRandom, GlobalMinTime.
    pub next: (f32, f32),
    pub rest: f32,
    pub probability: f32,
    /// MaxAmount, compté par UseClass.
    pub most: u32,
    pub class: i32,
    pub voice: Option<usize>,
    /// Debout, mains vides, sans dialogue à tenir.
    pub upright: bool,
    pub bare: bool,
    pub mute: bool,
    /// ForceUse : il passe avant les autres.
    pub forced: bool,
    pub constant: bool,
    /// InHostileZone : malgré son nom, seulement quand le joueur n'est pas en zone interdite (AI.cs).
    pub outside: bool,
    /// LookDirection.
    pub look: f32,
}

/// Dans quel état on choisit un geste.
pub struct Moment<'a> {
    pub state: &'a str,
    /// Celui qu'il regarde : son AIType, et à quelle distance.
    pub focus: Option<(&'a str, f32)>,
    pub upright: bool,
    pub armed: bool,
    pub talks: bool,
    pub trespass: bool,
    pub voice: Option<usize>,
}

impl Line {
    /// Ceux d'une fiche ; `file` : son nom.
    pub fn list(root: Node, file: &str) -> Vec<Line> {
        let read = |(i, n): (usize, Node)| {
            let mut key = DefaultHasher::new();
            (file.to_lowercase().replace('/', "\\"), i).hash(&mut key);
            let or = |name, default: f32| word(n, name).and_then(|t| t.trim().parse().ok()).unwrap_or(default);
            let own = |name| word(n, name).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string);
            Line {
                key: key.finish(),
                gate: Gate::read(n),
                states: words(n, "AIState"),
                focus: own("OnAITypeFocus").map(|f| f.to_lowercase()).filter(|f| f != "none"),
                near: value(n, "MinFocusDistance"),
                animation: own("Animation"),
                text: own("Text").unwrap_or_default(),
                sound: own("Sound").unwrap_or_default(),
                dialog: word(n, "DialogSound").map(str::trim) != Some("false"),
                vocal: says(n, "CharacterSound"),
                next: (or("NextGesture", 5.0), or("NextGestureRandom", 0.0)),
                rest: or("GlobalMinTime", 0.0),
                probability: or("Probability", 1.0),
                most: or("MaxAmount", 0.0) as u32,
                class: or("UseClass", 0.0) as i32,
                voice: word(n, "VoiceType").and_then(|t| t.trim().parse().ok()),
                upright: words(n, "State").iter().any(|s| s == "UP"),
                bare: says(n, "NoWeapon"),
                mute: says(n, "OnlyIfNoDialog"),
                forced: says(n, "ForceUse"),
                constant: says(n, "ConstantUse"),
                outside: says(n, "InHostileZone"),
                look: child(n, "LookDirection").map_or(0.0, |d| value(d, "X")),
            }
        };
        root.descendants().filter(|n| n.has_tag_name("GestureType")).enumerate().map(read).collect()
    }

    pub fn suits(&self, state: &str) -> bool {
        self.states.is_empty() || self.states.iter().any(|s| s == state)
    }

    /// « NULL » voudrait dire qu'il ne regarde personne, mais le jeu écarte alors le geste dans tous les cas.
    pub fn fits(&self, now: &Moment) -> bool {
        self.suits(now.state)
            && self.focus.as_deref().is_none_or(|f| now.focus.is_some_and(|(kind, _)| kind == f))
            && (self.near <= 0.0 || now.focus.is_none_or(|(_, far)| far <= self.near))
            && (!self.upright || now.upright)
            && !(self.bare && now.armed)
            && !(self.mute && now.talks)
            && !(self.outside && (now.trespass || now.focus.is_none()))
            && !self.voice.zip(now.voice).is_some_and(|(a, b)| a != b)
    }

    /// Repères à chercher dans la banque : dans sa voix d'abord.
    pub fn cues(&self, voice: Option<usize>) -> Vec<String> {
        voice.filter(|v| *v > 0).map(|v| format!("{}-{v}", self.sound)).into_iter().chain([self.sound.clone()]).collect()
    }
}

/// Ce qui attire le regard d'un personnage, et l'humeur où cela le met (CharacterAction à Focus).
#[derive(Clone, PartialEq, Debug)]
pub struct Gaze {
    pub gate: Gate,
    pub kinds: Vec<String>,
    pub within: f32,
    pub lost: f32,
    pub through: bool,
    /// IgnoreLOS : même dans son dos.
    pub behind: bool,
    /// OnFocusAIState.
    pub state: String,
    /// NoGestures, ResetGesturesOnNewFocus et NoLookAt.
    pub quiet: bool,
    pub afresh: bool,
    pub aloof: bool,
    /// isAIState et notAIState.
    pub only: Vec<String>,
    pub never: Vec<String>,
    /// IsCharging et InThreatenZone.
    pub charging: bool,
    pub menace: bool,
    /// OffDelay, MinDistance, FirstFocusMaxSpeed.
    pub off: f32,
    pub least: f32,
    pub speed: f32,
    /// NotAfterGesture et MaxGestures.
    pub once: bool,
    pub most: usize,
}

/// Celui que l'on pourrait regarder.
pub struct Seen<'a> {
    pub kind: &'a str,
    pub far: f32,
    pub speed: f32,
    pub charging: bool,
    pub menace: bool,
    /// On le regardait déjà.
    pub known: bool,
}

impl Gaze {
    /// Les conditions qui ne sont pas portées excluent.
    pub fn list(root: Node) -> Vec<Gaze> {
        const OTHERS: [&str; 15] = [
            "HasAttackers", "NoAttackers", "IsAttacker", "IsLockPicking", "IsDestroyingObjects", "InHostileZone", "Special_CocytusShadesFromBack", "MusicType",
            "OnInteractTime", "AttackingOwner", "MaxFocusHealthPercent", "FocusAIState", "NeededPotion", "FocusInWater", "LastPreviousAttack",
        ];
        let read = |n: Node| {
            if !says(n, "Focus") || OTHERS.iter().any(|o| child(n, o).is_some()) {
                return None;
            }
            let or = |name, default: f32| Some(value(n, name)).filter(|v| *v != 0.0).unwrap_or(default);
            let within = or("FocusDistance", 20.0);
            Some(Gaze {
                gate: Gate::read(n),
                kinds: words(n, "AIType").iter().map(|w| w.to_lowercase()).collect(),
                within,
                lost: or("FocusLostDistance", 30.0).max(within),
                through: says(n, "IgnoreWalls") || says(n, "IgnoreWallsToFirstFind"),
                behind: says(n, "IgnoreLOS"),
                state: word(n, "OnFocusAIState").map_or("", str::trim).to_string(),
                quiet: says(n, "NoGestures"),
                afresh: says(n, "ResetGesturesOnNewFocus"),
                aloof: says(n, "NoLookAt"),
                only: words(n, "isAIState"),
                never: words(n, "notAIState"),
                charging: says(n, "IsCharging"),
                menace: says(n, "InThreatenZone"),
                off: value(n, "OffDelay"),
                least: value(n, "MinDistance"),
                speed: value(n, "FirstFocusMaxSpeed"),
                once: says(n, "NotAfterGesture"),
                most: value(n, "MaxGestures") as usize,
            })
        };
        root.descendants().filter(|n| n.has_tag_name("CharacterAction")).filter_map(read).collect()
    }

    /// CheckActionTypes. `state` : l'humeur de celui qui regarde.
    pub fn catches(&self, state: &str, seen: &Seen) -> bool {
        self.kinds.iter().any(|k| seen.kind.split_whitespace().any(|s| s == k))
            && seen.far < if seen.known { self.lost } else { self.within }
            && seen.far >= self.least
            && (self.only.is_empty() || self.only.iter().any(|s| s == state))
            && !self.never.iter().any(|s| s == state)
            && (!self.charging || seen.charging)
            && (!self.menace || seen.menace)
            && (self.speed <= 0.0 || seen.known || seen.speed <= self.speed)
    }
}

/// Ce qu'un personnage dit et regarde en ce moment.
#[derive(Default)]
pub struct Tongue {
    /// Gestes et regards que l'histoire laisse valoir, par rang dans sa fiche.
    pub lines: Vec<usize>,
    pub gazes: Vec<usize>,
    /// FocusCharacterAction, et jusqu'à quand il vaut encore.
    pub gaze: Option<(usize, f32)>,
    /// FindCharacter : le joueur ou le rang d'un autre plus un, et jusqu'à quand il s'en souvient.
    pub target: Option<(usize, f32)>,
    /// Où était le joueur, et voit-il celui qu'il combat ?
    pub hero: Vec2,
    pub sees: bool,
    /// AIState au pas précédent.
    pub state: String,
    /// Geste choisi, quand il finit, et quand il en cherchera un autre.
    pub line: Option<usize>,
    pub until: f32,
    pub next: f32,
    pub voice: Option<usize>,
    /// GestureCount.
    pub counts: std::collections::HashMap<i32, u32>,
    /// Sous-titre, et jusqu'à quand.
    pub caption: Option<(String, f32)>,
}

/// Voit-il ce qui est là ? Tout, sauf un cône de soixante degrés dans son dos.
pub fn faces(at: Vec2, left: bool, to: Vec2) -> bool {
    let (dx, dy) = (to.0 - at.0, to.1 - at.1);
    (if left { dx } else { -dx }) < 0.5 * dx.hypot(dy)
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = "<C><Gestures>
        <GestureType><AIState>STATIONARY WANDER</AIState><OnAITypeFocus>PLAYER</OnAITypeFocus><Text>Hey</Text><Sound>ai-civilians-07</Sound><VoiceType>1</VoiceType><NextGesture>20</NextGesture><NextGestureRandom>5</NextGestureRandom></GestureType>
        <GestureType><OnAITypeFocus>NULL</OnAITypeFocus><Animation>gesture-clothes</Animation></GestureType>
        </Gestures><CharacterActions>
        <CharacterAction><AIType>PLAYER</AIType><OnFocusAIState>COWER</OnFocusAIState><Focus>true</Focus><FocusDistance>10</FocusDistance><IsCharging>true</IsCharging><notAIState>COMBAT SCARED</notAIState></CharacterAction>
        <CharacterAction><AIType>PLAYER</AIType><Attack>true</Attack></CharacterAction>
        </CharacterActions></C>";

    #[test]
    fn choisit_ses_mots() {
        let doc = roxmltree::Document::parse(XML).unwrap();
        let lines = Line::list(doc.root_element(), "a");
        let now = |state, focus, voice| Moment { state, focus, upright: true, armed: false, talks: false, trespass: false, voice };
        let hero = Some(("player", 5.0));
        assert!(lines[0].fits(&now("WANDER", hero, None)) && !lines[0].fits(&now("COMBAT", hero, None)));
        assert!(!lines[0].fits(&now("WANDER", None, None)) && !lines[0].fits(&now("WANDER", hero, Some(0))));
        assert!(!lines[1].fits(&now("WANDER", None, None)) && lines[1].dialog);
        assert_eq!(lines[0].cues(Some(1)), ["ai-civilians-07-1", "ai-civilians-07"]);
        assert_ne!(lines[0].key, lines[1].key);
    }

    #[test]
    fn regarde_qui_le_menace() {
        let doc = roxmltree::Document::parse(XML).unwrap();
        let gazes = Gaze::list(doc.root_element());
        assert_eq!(gazes.len(), 1);
        let seen = |far, charging, known| Seen { kind: "player", far, speed: 0.0, charging, menace: false, known };
        assert!(gazes[0].catches("STATIONARY", &seen(8.0, true, false)) && !gazes[0].catches("SCARED", &seen(8.0, true, false)));
        assert!(!gazes[0].catches("STATIONARY", &seen(8.0, false, false)) && !gazes[0].catches("STATIONARY", &seen(12.0, true, false)));
        assert!(gazes[0].catches("STATIONARY", &seen(12.0, true, true)));
        assert!(faces((0.0, 0.0), true, (-5.0, 0.0)) && faces((0.0, 0.0), true, (1.0, -5.0)) && !faces((0.0, 0.0), true, (5.0, 0.0)));
    }
}
