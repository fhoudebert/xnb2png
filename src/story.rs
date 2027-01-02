//! Déclencheurs de l'histoire (Engine.cs : AddLevelTrigger, AddWorldTrigger, IsTriggered, RunEvent) et objectifs.
//!
//! Un déclencheur est un mot que l'on retient, pour le niveau ou pour toute la partie. L'ajouter agit sur
//! les objets dont l'étiquette (Tag) est ce mot, puis fait avancer les objectifs qui l'attendent. Ce module
//! ne connaît ni le décor ni les personnages : il rend des effets (`Deed`) que le jeu applique.
use crate::character::find;
use crate::chatter::{Gaze, Line};
use crate::errands::{Errand, Follow};
use crate::feuds::{Crime, Feud};
use crate::keys::Verb;
use crate::langue::phrase;
use roxmltree::{Document, Node};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

fn child<'a>(node: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    node.children().find(|c| c.has_tag_name(name))
}

fn text(node: Node, name: &str) -> Option<String> {
    node.children().find(|c| c.has_tag_name(name))?.text().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string)
}

fn flag(node: Node, name: &str) -> bool {
    text(node, name).as_deref() == Some("true")
}

fn number<T: std::str::FromStr>(node: Node, name: &str) -> Option<T> {
    text(node, name)?.parse().ok()
}

/// Les <string> d'une liste.
fn strings(node: Node, name: &str) -> Vec<String> {
    let list = node.children().filter(|c| c.has_tag_name(name)).flat_map(|l| l.children());
    list.filter_map(|s| s.text()).map(str::trim).filter(|t| !t.is_empty()).map(str::to_string).collect()
}

/// IsTriggered : des mots séparés par des espaces, tous nécessaires, ou un seul s'il y a « || » ; « !mot »
/// quand il ne doit pas avoir eu lieu. Les parenthèses font des groupes, que l'on combine de même.
pub fn holds(condition: &str, known: &impl Fn(&str) -> bool) -> bool {
    let group = |line: &str| {
        let word = |w: &str| w.strip_prefix('!').map_or_else(|| known(w), |w| !known(w));
        let mut words = line.split_whitespace().filter(|w| *w != "||").peekable();
        // Un groupe vide n'est jamais vrai.
        words.peek().is_some() && if line.contains("||") { words.any(word) } else { words.all(word) }
    };
    let mut groups = condition.split(['(', ')']).filter(|g| !g.trim().is_empty() && g.trim() != "||").peekable();
    groups.peek().is_some() && if condition.contains("||") { groups.any(group) } else { groups.all(group) }
}

/// IsTriggered et IsNotTriggered d'un événement, d'une action, d'un dialogue.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Gate {
    pub when: Option<String>,
    pub unless: Option<String>,
}

impl Gate {
    pub fn read(node: Node) -> Gate {
        Gate { when: text(node, "IsTriggered"), unless: text(node, "IsNotTriggered") }
    }

    /// DisableUnlessTriggered et DisableIfTriggered.
    pub fn presence(node: Node) -> Gate {
        Gate { when: text(node, "DisableUnlessTriggered"), unless: text(node, "DisableIfTriggered") }
    }

    pub fn is_free(&self) -> bool {
        self.when.is_none() && self.unless.is_none()
    }

    pub fn open(&self, holds: impl Fn(&str) -> bool) -> bool {
        self.when.as_deref().is_none_or(&holds) && !self.unless.as_deref().is_some_and(&holds)
    }
}

/// Événement (Event.cs). Musique, sons, caméra et ralentis ne sont pas lus.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Event {
    gate: Gate,
    delay: f32,
    second: Option<Box<Event>>,
    messages: Vec<String>,
    deeds: Vec<Deed>,
    level: Option<String>,
    world: Option<String>,
    own: Option<String>,
    level_off: Option<String>,
    world_off: Option<String>,
}

impl Event {
    pub fn read(node: Node) -> Event {
        let messages = ["ConsoleMessage", "ConsoleMessageObjectiveText", "MessageBoxMessage"].iter().filter_map(|m| text(node, m)).collect();
        let mut deeds = Vec::new();
        for (list, deed) in [
            ("Remove", Deed::Remove as fn(String) -> Deed),
            ("Disable", Deed::Remove),
            ("Kill", Deed::Kill),
            ("TurnOn", |n| Deed::Light(n, true)),
            ("TurnOff", |n| Deed::Light(n, false)),
            ("Seal", Deed::Seal),
            ("UnSeal", Deed::Unseal),
        ] {
            deeds.extend(strings(node, list).into_iter().map(deed));
        }
        if flag(node, "RemoveOtherClassCharacters") {
            deeds.push(Deed::Alone(0));
        }
        deeds.extend(text(node, "SetCustomAnimation").map(|name| Deed::Pose(0, name)));
        deeds.extend(["PlaySound", "PlayCharacterSound"].into_iter().filter_map(|tag| text(node, tag)).filter(|s| !s.is_empty()).map(Deed::Ring));
        if let Some(music) = text(node, "TriggeredMusic").filter(|t| !t.is_empty()) {
            deeds.push(Deed::Tune(Some((music, flag(node, "TriggeredMusicKeepOnReturn")))));
        }
        for (tag, deed) in [("RemoveTriggeredMusic", Deed::Tune(None)), ("IntenseCombatMusic", Deed::Intense(true)), ("RemoveIntenseCombatMusic", Deed::Intense(false))] {
            deeds.extend(flag(node, tag).then_some(deed));
        }
        deeds.extend(number(node, "VictoryMusicTime").filter(|t| *t != 0.0).map(Deed::Victory));
        deeds.extend(number(node, "CombatMusicTime").filter(|t| *t > 0.0).map(Deed::Battle));
        if flag(node, "SaveGame") {
            deeds.push(Deed::Save);
        }
        Event {
            gate: Gate::read(node),
            delay: number(node, "Delay").unwrap_or(0.0),
            second: child(node, "SecondEvent").map(|n| Box::new(Event::read(n))),
            messages,
            deeds,
            level: text(node, "AddTrigger"),
            world: text(node, "AddWorldTrigger"),
            own: text(node, "AddSelfTrigger"),
            level_off: text(node, "TurnOffTriggers"),
            world_off: text(node, "TurnOffWorldTriggers"),
        }
    }

    /// Ses déclencheurs sont-ils déjà connus ? Il ne se reproduit pas, alors.
    pub fn is_past(&self, holds: impl Fn(&str) -> bool) -> bool {
        self.level.as_deref().is_some_and(holds)
    }

    /// Il n'a aucun effet, pas même un son.
    pub fn is_void(&self) -> bool {
        self.is_idle() && self.deeds.is_empty() && self.second.as_ref().is_none_or(|s| s.is_void())
    }

    /// Il ne change rien à l'histoire : musique, ralenti...
    pub fn is_idle(&self) -> bool {
        let words = [&self.level, &self.world, &self.own, &self.level_off, &self.world_off];
        words.iter().all(|w| w.is_none()) && self.deeds.iter().all(Deed::only_heard) && self.messages.is_empty() && self.second.as_ref().is_none_or(|s| s.is_idle())
    }
}

/// Effet d'un déclencheur sur le niveau, ses habitants ou le joueur. Un nom est une étiquette ou un identifiant.
#[derive(Clone, PartialEq, Debug)]
pub enum Deed {
    /// Tout ce qui porte cette étiquette réagit : portes descellées, lampes basculées.
    Rouse(String),
    /// Le déclencheur est retiré : ces portes sont scellées de nouveau.
    Quell(String),
    Seal(String),
    Unseal(String),
    Remove(String),
    Kill(String),
    Light(String, bool),
    /// Ce personnage reste seul de sa classe.
    Alone(i32),
    /// SetCustomAnimation : ce personnage fait ce geste.
    Pose(i32, String),
    /// RemoveFromInventoryOnTrigger : ces objets quittent le sac.
    Forfeit(String),
    /// Cet objet aussi.
    Yield(&'static str),
    Say(String),
    /// Un conseil, avec la touche de cette action.
    Teach(&'static str, Verb),
    /// PlaySound, et PlayCharacterSound.
    Ring(String),
    /// TriggeredMusic, et si elle attend le joueur quand il part ; None : celle du lieu revient.
    Tune(Option<(String, bool)>),
    /// VictoryMusicTime et CombatMusicTime : pour tant de secondes.
    Victory(f32),
    Battle(f32),
    /// IntenseCombatMusic.
    Intense(bool),
    Save,
}

impl Deed {
    /// Un son ou une musique.
    fn only_heard(&self) -> bool {
        matches!(self, Deed::Ring(_) | Deed::Tune(_) | Deed::Victory(_) | Deed::Battle(_) | Deed::Intense(_))
    }
}

/// DialogType : quand un personnage parle au joueur, et ce que cela entraîne. Les répliques sont dans Dialog.
#[derive(Clone, PartialEq, Debug)]
pub struct Talk {
    /// Adressé à un autre : on l'entend à travers les murs.
    pub overheard: bool,
    pub gate: Gate,
    /// ForceConversation : il parle de lui-même à cette distance.
    pub forced: Option<f32>,
    /// MaxAmount ; 0 : sans limite. Les dialogues de même UseClass partagent le compte.
    pub most: u32,
    pub class: i32,
    /// AIState où il a lieu ; vide : tous.
    pub moods: Vec<String>,
    /// PlayerCombat : même en plein combat.
    pub in_combat: bool,
    /// Parts de santé entre lesquelles il a lieu.
    pub health: (f32, f32),
    /// Conversation (relative au dossier Dialog), sa première branche, ou une au hasard (RandomBranch).
    pub file: String,
    pub start: Option<String>,
    pub random: bool,
    /// CutScene : le joueur écoute sans bouger, et ses ennemis attendent, sauf AllowOtherMovement.
    pub scene: bool,
    pub others_move: bool,
    /// OtherCharacterIDs : étiquettes de ceux qui prennent aussi la parole.
    pub others: Vec<String>,
    /// NoFocus : il ne se tourne pas vers le joueur ; FocusCameraOnSpeaker : la caméra ne montre que lui.
    pub aloof: bool,
    pub close_up: bool,
    /// HasBuyItems : il lui faut quelque chose à vendre ou à offrir ; NeededItems : ses cadeaux ne se refusent pas.
    pub sells: bool,
    pub needed: bool,
    /// EndDelay.
    pub pause: f32,
    /// GuardStop : il arrête le joueur et demande une amende, s'il a de quoi (HasCoins).
    pub fine: bool,
    pub coins: u32,
    before: Event,
    after: Event,
}

impl Talk {
    /// None s'il ne change rien.
    fn read(node: Node) -> Option<Talk> {
        let event = |name| child(node, name).map(Event::read).unwrap_or_default();
        let (before, after) = (event("BeforeDialogEvent"), event("AfterDialogEvent"));
        let others = text(node, "AIType").is_some_and(|t| !t.split_whitespace().any(|w| w == "PLAYER"));
        let file = text(node, "Dialog").unwrap_or_default().replace("\\\\", "/").replace('\\', "/");
        // Ce qu'un personnage dit à un autre ne compte que si l'histoire en dépend.
        let others = others && (after.is_idle() || !flag(node, "ForceConversation") || Gate::read(node).is_free());
        if (before.is_idle() && after.is_idle() && file.is_empty()) || others {
            return None;
        }
        Some(Talk {
            overheard: text(node, "AIType").is_some_and(|t| !t.split_whitespace().any(|w| w == "PLAYER")),
            gate: Gate::read(node),
            forced: flag(node, "ForceConversation").then(|| number(node, "ForceDistance").unwrap_or(20.0)),
            most: number(node, "MaxAmount").unwrap_or(0),
            class: number(node, "UseClass").unwrap_or(0),
            moods: text(node, "AIState").map_or_else(Vec::new, |t| t.split_whitespace().map(str::to_string).collect()),
            in_combat: flag(node, "PlayerCombat"),
            health: (number(node, "MinHealthPercent").unwrap_or(0.0) / 100.0, number(node, "MaxHealthPercent").unwrap_or(f32::MAX) / 100.0),
            file,
            start: text(node, "StartingBranch"),
            random: flag(node, "RandomBranch"),
            scene: flag(node, "CutScene"),
            others_move: flag(node, "AllowOtherMovement"),
            others: strings(node, "OtherCharacterIDs"),
            aloof: flag(node, "NoFocus"),
            close_up: flag(node, "FocusCameraOnSpeaker"),
            sells: flag(node, "HasBuyItems"),
            needed: flag(node, "NeededItems"),
            pause: number(node, "EndDelay").unwrap_or(0.0),
            fine: flag(node, "GuardStop"),
            coins: number(node, "HasCoins").unwrap_or(0.0) as u32,
            before,
            after,
        })
    }

    /// Sans ses répliques, il ne change rien.
    pub fn is_idle(&self) -> bool {
        self.before.is_idle() && self.after.is_idle()
    }
}

/// CharacterAction d'attaque soumise à un déclencheur, et distance à laquelle elle prend.
#[derive(Clone, PartialEq, Debug)]
pub struct Fight {
    pub gate: Gate,
    pub within: f32,
    /// IgnoreLOS.
    pub keen: bool,
}

impl Fight {
    /// Celles d'une fiche ou d'une liste d'actions. Les autres conditions ne sont pas portées : elles excluent.
    pub fn list(root: Node) -> Vec<Fight> {
        const OTHERS: [&str; 6] = ["IsAttacker", "Has", "NoAttackers", "MinHealth", "MaxHealth", "Probability"];
        let read = |a: Node| {
            let mut gate = Gate::read(a);
            // Une ombre du Cocyte attend que la barque soit passée : le scénario le lui dira.
            if flag(a, "Special_CocytusShadesFromBack") {
                gate.when = Some(format!("{} astern", gate.when.unwrap_or_default()));
            }
            let player = text(a, "AIType").is_some_and(|t| t.split_whitespace().any(|w| w == "PLAYER"));
            let other = a.children().any(|c| OTHERS.iter().any(|o| c.tag_name().name().starts_with(o)));
            // Certains dieux n'ont pas Attack : l'état de combat suffit, une fois le mot venu.
            let fights = flag(a, "Attack") || (gate.when.is_some() && text(a, "OnFocusAIState").as_deref() == Some("COMBAT"));
            (fights && player && !other && !gate.is_free()).then(|| Fight { gate, within: number(a, "FocusDistance").unwrap_or(0.0), keen: flag(a, "IgnoreLOS") })
        };
        root.descendants().filter(|n| n.has_tag_name("CharacterAction")).filter_map(read).collect()
    }
}

/// Ce que l'histoire change à un personnage.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Part {
    pub presence: Gate,
    /// IngoreHitsUnlessTriggered, NoDeathUnlessTriggered et InvisibleUnlessTriggered.
    pub untouchable: Option<String>,
    pub no_death: Option<String>,
    pub hidden: Option<String>,
    pub fights: Vec<Fight>,
    /// EventOnDeath : quand le dernier de sa classe meurt ; EventOnSelfDeath : à sa mort.
    pub last_death: Option<Event>,
    pub death: Option<Event>,
    pub talks: Vec<Talk>,
    /// Où il va, et quand il accompagne le joueur.
    pub errands: Vec<Errand>,
    pub follows: Vec<Follow>,
    /// Ennemis et frayeurs, et NoTargetUnlessTriggered : quand on peut s'en prendre à lui.
    pub feuds: Vec<Feud>,
    pub spared: Option<String>,
    /// Une action sans condition lui fait voir le joueur à travers les murs (IgnoreLOS).
    pub keen: bool,
    /// Ce qu'il dit au passage, en combien de voix (VoiceAmount), et qui attire son regard.
    pub lines: Vec<Line>,
    pub voices: usize,
    pub gazes: Vec<Gaze>,
    /// Ce qu'il ne tolère pas.
    pub crimes: Vec<Crime>,
}

impl Part {
    /// Complète avec une fiche parente : ce qui est déjà défini l'emporte.
    pub fn merge(&mut self, root: Node) {
        let presence = Gate::presence(root);
        self.presence.when = self.presence.when.take().or(presence.when);
        self.presence.unless = self.presence.unless.take().or(presence.unless);
        self.untouchable = self.untouchable.take().or_else(|| text(root, "IngoreHitsUnlessTriggered"));
        self.no_death = self.no_death.take().or_else(|| text(root, "NoDeathUnlessTriggered"));
        self.spared = self.spared.take().or_else(|| text(root, "NoTargetUnlessTriggered"));
        self.hidden = self.hidden.take().or_else(|| text(root, "InvisibleUnlessTriggered"));
        let event = |name| child(root, name).map(Event::read).filter(|e| !e.is_void());
        self.last_death = self.last_death.take().or_else(|| event("EventOnDeath"));
        self.death = self.death.take().or_else(|| event("EventOnSelfDeath"));
        let keen = |a: Node| flag(a, "IgnoreLOS") && Gate::read(a).is_free() && text(a, "AIType").is_some_and(|t| t.split_whitespace().any(|w| w == "PLAYER"));
        self.keen |= root.descendants().filter(|n| n.has_tag_name("CharacterAction")).any(keen);
        self.borrow(root);
    }

    /// Buts et dialogues d'une autre fiche, si celle-ci n'en a pas.
    pub fn borrow(&mut self, root: Node) {
        if self.errands.is_empty() {
            self.errands = Errand::list(root);
        }
        if self.talks.is_empty() {
            // Dans l'ordre de la fiche : le dernier possible l'emporte.
            self.talks = root.descendants().filter(|n| n.has_tag_name("DialogType")).filter_map(Talk::read).collect();
        }
    }
}

/// Ce que l'histoire attache à une classe d'objet.
#[derive(Clone, Default, Debug)]
pub struct Cue {
    pub presence: Gate,
    /// PickUpEvent, UnlockedEvent et BrokenEvent.
    pub taken: Option<Event>,
    pub unlocked: Option<Event>,
    pub broken: Option<Event>,
    /// RemoveFromInventoryOnTrigger.
    pub forfeit: Option<String>,
    /// DivineRiseMap et DivineRiseTag : où cet objet emporte celui qui le prend.
    pub rise: Option<(String, String)>,
    /// ExtraPickupItems : ce qui vient avec. Le grappin et la plume d'Héra ne sont pas encore portés.
    pub extras: Vec<String>,
}

impl Cue {
    pub fn load(content: &Path, classfile: &str) -> Cue {
        let (mut cue, mut next) = (Cue::default(), Some(classfile.replace("\\\\", "/").replace('\\', "/")));
        for _ in 0..16 {
            let Some(xml) = next.take().and_then(|c| find(content, &format!("GameObjects/{c}.xml"))).and_then(|p| fs::read_to_string(p).ok()) else { break };
            let Ok(doc) = Document::parse(xml.trim_start_matches('\u{feff}')) else { break };
            let root = doc.root_element();
            let event = |name| child(root, name).map(Event::read).filter(|e| !e.is_void());
            if cue.presence.is_free() {
                cue.presence = Gate::presence(root);
            }
            cue.taken = cue.taken.or_else(|| event("PickUpEvent"));
            cue.unlocked = cue.unlocked.or_else(|| event("UnlockedEvent"));
            cue.broken = cue.broken.or_else(|| event("BrokenEvent"));
            cue.forfeit = cue.forfeit.or_else(|| text(root, "RemoveFromInventoryOnTrigger"));
            cue.rise = cue.rise.or_else(|| Some((text(root, "DivineRiseMap")?, text(root, "DivineRiseTag").unwrap_or_default())));
            if let Some(list) = child(root, "ExtraPickupItems") {
                cue.extras.extend(list.children().filter_map(|c| c.text()).map(|t| t.trim().replace("\\\\", "/").replace('\\', "/")).filter(|t| t.starts_with("Weapons/")));
            }
            next = text(root, "BaseFile").map(|b| b.replace("\\\\", "/").replace('\\', "/"));
        }
        cue
    }
}

struct Objective {
    id: i32,
    description: String,
    /// OffTrigger : le mot qui l'accomplit.
    off: String,
    /// ShowObjectiveTextsIfTriggered : sa description s'affiche à ce mot.
    shown: Option<String>,
    complete: Event,
    quiet: bool,
    quiet_end: bool,
    /// SeaMapObjective : sa place sur la carte des mers.
    mark: Option<(f32, f32)>,
}

struct Pack {
    id: i32,
    /// Région où il commence ; None : partout.
    section: Option<String>,
    on: String,
    gate: Gate,
    title: Option<String>,
    quiet: bool,
    completed: Event,
    objectives: Vec<Objective>,
}

/// Ce que l'histoire retient pour toute la partie.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Saga {
    /// WorldTriggers.
    pub world: BTreeSet<String>,
    /// FoundObjectivePacks, CompletedObjectives et CompletedObjectivePacks.
    pub found: BTreeSet<i32>,
    pub done: BTreeSet<i32>,
    pub finished: BTreeSet<i32>,
}

/// L'histoire, vue du niveau où l'on est.
#[derive(Default)]
pub struct Story {
    level: String,
    section: Option<String>,
    /// LevelTriggers : ils restent avec le niveau.
    pub local: BTreeSet<String>,
    /// SelfTriggered, par personnage.
    own: BTreeMap<i32, BTreeSet<String>>,
    /// <Events> de Singleplayer.xml : le mot, et ce qu'il entraîne.
    events: Vec<(String, Event)>,
    packs: Vec<Pack>,
    /// Événements à retardement : secondes restantes et personnage en cause.
    later: Vec<(f32, Option<i32>, Event)>,
    deeds: Vec<Deed>,
    /// Change dès qu'une condition a pu changer.
    pub turn: u32,
    /// Événements imbriqués : un garde-fou contre une boucle dans les fichiers.
    depth: u32,
}

impl Story {
    pub fn load(content: &Path, level: &str, local: BTreeSet<String>) -> Story {
        let read = |name: &str| find(content, name).and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
        Story::parse(&read("Settings/Singleplayer.xml"), &read("Settings/Objectives.xml"), level, local)
    }

    fn parse(maps: &str, objectives: &str, level: &str, local: BTreeSet<String>) -> Story {
        let mut story = Story { level: level.to_string(), local, turn: 1, ..Story::default() };
        if let Ok(doc) = Document::parse(maps.trim_start_matches('\u{feff}')) {
            let root = doc.root_element();
            let map = root.descendants().filter(|n| n.has_tag_name("Map")).find(|m| text(*m, "FileName").is_some_and(|f| f.eq_ignore_ascii_case(level)));
            let sections: Vec<String> = root.children().filter(|n| n.has_tag_name("WorldmapSections")).flat_map(|n| n.children()).filter_map(|s| text(s, "Name")).collect();
            story.section = map.and_then(|m| text(m, "Section")).filter(|s| sections.contains(s));
            story.level = map.and_then(|m| text(m, "FileName")).unwrap_or(story.level);
            let events = root.children().filter(|n| n.has_tag_name("Events")).flat_map(|n| n.children());
            story.events = events.filter_map(|e| Some((text(e, "TriggerToRun")?, Event::read(e)))).filter(|(_, e)| !e.is_void()).collect();
        }
        if let Ok(doc) = Document::parse(objectives.trim_start_matches('\u{feff}')) {
            story.packs = doc.root_element().descendants().filter(|n| n.has_tag_name("ObjectivePack")).filter_map(|p| {
                let event = |n: Node, name| child(n, name).map(Event::read).unwrap_or_default();
                let list = p.children().filter(|n| n.has_tag_name("Objectives")).flat_map(|n| n.children()).filter_map(|o| {
                    Some(Objective {
                        id: number(o, "ID")?,
                        description: text(o, "Description").unwrap_or_default(),
                        off: text(o, "OffTrigger").unwrap_or_default(),
                        shown: text(o, "ShowObjectiveTextsIfTriggered"),
                        complete: event(o, "OnCompleteEvent"),
                        quiet: flag(o, "NoPopUps"),
                        quiet_end: flag(o, "NoCompletePopup"),
                        mark: child(o, "SeaMapObjective").and_then(|m| Some((number(m, "X")?, number(m, "Y")?))),
                    })
                });
                Some(Pack { id: number(p, "ID")?, section: text(p, "Section"), on: text(p, "OnTrigger")?, gate: Gate::read(p), title: text(p, "MainLevelDescription"), quiet: flag(p, "NoPopUps"), completed: event(p, "CompletedEvent"), objectives: list.collect() })
            }).collect();
        }
        story
    }

    /// CheckTrigger : le nom du niveau et celui de sa région comptent aussi.
    fn knows(&self, saga: &Saga, who: Option<i32>, word: &str) -> bool {
        self.level == word || self.section.as_deref() == Some(word) || self.local.contains(word) || saga.world.contains(word) || who.and_then(|w| self.own.get(&w)).is_some_and(|o| o.contains(word))
    }

    pub fn holds(&self, saga: &Saga, who: Option<i32>, condition: &str) -> bool {
        holds(condition, &|word| self.knows(saga, who, word))
    }

    /// SelfTriggered : des mots que seul ce personnage connaît.
    pub fn brief(&mut self, who: i32, words: &str) {
        self.own.entry(who).or_default().extend(words.split_whitespace().map(str::to_string));
    }

    /// Ce qui est arrivé depuis la dernière lecture.
    pub fn deeds(&mut self) -> Vec<Deed> {
        std::mem::take(&mut self.deeds)
    }

    /// Le joueur entre dans le niveau.
    pub fn enter(&mut self, saga: &mut Saga) {
        let level = self.level.clone();
        self.deeds.push(Deed::Rouse(level.clone()));
        self.events_of(saga, &level);
        self.pursue(saga, &level);
    }

    /// AddLevelTrigger.
    pub fn add(&mut self, saga: &mut Saga, words: &str) {
        for word in words.split_whitespace() {
            self.deeds.push(Deed::Rouse(word.to_string()));
            self.events_of(saga, word);
            self.special(word);
            self.local.insert(word.to_string());
            self.turn += 1;
            self.pursue(saga, word);
        }
    }

    /// AddWorldTrigger.
    pub fn add_world(&mut self, saga: &mut Saga, words: &str) {
        for word in words.split_whitespace() {
            self.deeds.push(Deed::Rouse(word.to_string()));
            self.pursue(saga, word);
            self.special(word);
            self.events_of(saga, word);
            saga.world.insert(word.to_string());
            self.turn += 1;
        }
    }

    /// RemoveLevelTrigger : il s'arrête au premier mot inconnu.
    pub fn drop_level(&mut self, words: &str) {
        for word in words.split_whitespace() {
            if !self.local.remove(word) {
                break;
            }
            self.deeds.push(Deed::Quell(word.to_string()));
            self.turn += 1;
        }
    }

    /// RemoveWorldTrigger : les portes, elles, ne changent pas.
    pub fn drop_world(&mut self, saga: &mut Saga, words: &str) {
        for word in words.split_whitespace() {
            if !saga.world.remove(word) {
                break;
            }
            self.turn += 1;
        }
    }

    /// RunEvent. `who` : le personnage en cause.
    pub fn run(&mut self, saga: &mut Saga, event: &Event, who: Option<i32>) {
        if event.delay > 0.0 {
            if event.gate.open(|c| self.holds(saga, who, c)) {
                self.later.push((event.delay, who, Event { delay: 0.0, ..event.clone() }));
            }
            return;
        }
        if self.depth > 16 || !event.gate.open(|c| self.holds(saga, who, c)) {
            return;
        }
        self.depth += 1;
        if let Some(second) = &event.second {
            self.run(saga, second, who);
        }
        self.deeds.extend(event.messages.iter().cloned().map(Deed::Say));
        self.deeds.extend(event.deeds.iter().filter(|d| **d != Deed::Save).map(|d| match d {
            Deed::Alone(_) => Deed::Alone(who.unwrap_or(0)),
            Deed::Pose(_, name) => Deed::Pose(who.unwrap_or(0), name.clone()),
            other => other.clone(),
        }));
        if let Some(words) = &event.level {
            self.add(saga, words);
        }
        if let Some(words) = &event.world {
            self.add_world(saga, words);
        }
        if let (Some(words), Some(who)) = (&event.own, who) {
            self.own.entry(who).or_default().extend(words.split_whitespace().map(str::to_string));
            self.turn += 1;
        }
        if let Some(words) = &event.level_off {
            self.drop_level(words);
        }
        if let Some(words) = &event.world_off {
            self.drop_world(saga, words);
        }
        if event.deeds.contains(&Deed::Save) {
            self.deeds.push(Deed::Save);
        }
        self.depth -= 1;
    }

    /// Ce qu'entraîne un dialogue avant la première réplique, et après la dernière.
    pub fn open_talk(&mut self, saga: &mut Saga, talk: &Talk, who: i32) {
        self.run(saga, &talk.before, Some(who));
    }

    pub fn close_talk(&mut self, saga: &mut Saga, talk: &Talk, who: i32) {
        self.run(saga, &talk.after, Some(who));
    }

    /// Le temps passe pour les événements à retardement. Une durée infinie les règle tous.
    pub fn wait(&mut self, saga: &mut Saga, dt: f32) {
        // Un événement peut en entraîner d'autres, eux aussi à retardement.
        for _ in 0..8 {
            let (due, later) = std::mem::take(&mut self.later).into_iter().map(|(left, who, e)| (left - dt, who, e)).partition(|l| l.0 <= 0.0);
            self.later = later;
            let due: Vec<(f32, Option<i32>, Event)> = due;
            for (_, who, event) in &due {
                self.run(saga, event, *who);
            }
            if due.is_empty() || dt.is_finite() {
                break;
            }
        }
    }

    /// CheckForTriggeredEvents : le premier qui attend ce mot.
    fn events_of(&mut self, saga: &mut Saga, word: &str) {
        if let Some(event) = self.events.iter().find(|(w, _)| w == word).map(|(_, e)| e.clone()) {
            self.run(saga, &event, None);
        }
    }

    /// SpecialTriggers.
    fn special(&mut self, word: &str) {
        if word.contains("remove-") {
            self.deeds.push(Deed::Forfeit(word.to_string()));
        }
        if word == "DemetersSheaf" {
            self.deeds.push(Deed::Yield("Symbols/persephone_warmth"));
        }
        // TriggerObjectives : deux conseils écrits en dur, avec la touche du portage.
        let advice = match word {
            "CraftNow" => Deed::Teach("Press {} to craft useful items.", Verb::Craft),
            "MapTutorial" if !self.local.contains(word) => Deed::Teach("Press {} to view objectives", Verb::Journal),
            "craft-bombs" => Deed::Say("Craft Greek Fire to break open cracked wall".to_string()),
            _ => return,
        };
        self.deeds.push(advice);
    }

    /// TriggerObjectives : ce mot accomplit-il un objectif, ou en donne-t-il un nouveau ?
    fn pursue(&mut self, saga: &mut Saga, word: &str) {
        let mut events = Vec::new();
        for pack in &self.packs {
            if !saga.found.contains(&pack.id) || saga.finished.contains(&pack.id) {
                continue;
            }
            for o in &pack.objectives {
                if o.shown.as_deref() == Some(word) && !o.quiet && !saga.done.contains(&o.id) {
                    self.deeds.push(Deed::Say(o.description.clone()));
                }
                if o.off == word && saga.done.insert(o.id) {
                    if !(pack.quiet || o.quiet || o.quiet_end) {
                        self.deeds.push(Deed::Say(phrase("Objective Complete - {}", &[&o.description])));
                    }
                    events.push(o.complete.clone());
                }
            }
            if pack.objectives.iter().all(|o| saga.done.contains(&o.id)) {
                saga.finished.insert(pack.id);
                events.push(pack.completed.clone());
            }
        }
        for event in &events {
            self.run(saga, event, None);
        }
        let here = |p: &&Pack| p.section.is_none() || self.section.is_none() || p.section == self.section;
        let new = self.packs.iter().find(|p| p.on == word).filter(|p| p.gate.open(|c| self.holds(saga, None, c))).filter(here);
        let Some(pack) = new.filter(|p| !saga.finished.contains(&p.id) && !saga.found.contains(&p.id)) else { return };
        saga.found.insert(pack.id);
        if !pack.quiet {
            let many = pack.objectives.len() > 1;
            let what = if many { pack.title.clone() } else { pack.objectives.first().map(|o| o.description.clone()) };
            let (head, full) = if many { ("New Objectives", "New Objectives - {}") } else { ("New Objective", "New Objective - {}") };
            self.deeds.push(Deed::Say(what.map_or_else(|| head.to_string(), |w| phrase(full, &[&w]))));
        }
    }

    /// Les objectifs en cours ici, et s'ils sont accomplis.
    /// Objectifs à accomplir, sur la carte des mers.
    pub fn marks(&self, saga: &Saga) -> Vec<(f32, f32)> {
        let open = self.packs.iter().filter(|p| saga.found.contains(&p.id) && !saga.finished.contains(&p.id));
        open.flat_map(|p| &p.objectives).filter(|o| !saga.done.contains(&o.id)).filter_map(|o| o.mark).collect()
    }

    pub fn objectives(&self, saga: &Saga) -> Vec<(&str, bool)> {
        let open = self.packs.iter().filter(|p| saga.found.contains(&p.id) && !saga.finished.contains(&p.id));
        let here = open.filter(|p| p.section.is_none() || p.section == self.section);
        here.flat_map(|p| &p.objectives).filter(|o| !o.description.is_empty()).map(|o| (o.description.as_str(), saga.done.contains(&o.id))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAPS: &str = "<S><Events><Event><TriggerToRun>sentryoff</TriggerToRun><ConsoleMessage>off</ConsoleMessage></Event></Events>
        <SinglePlayerMaps><Map><FileName>Bois</FileName><Section>Foret</Section></Map></SinglePlayerMaps>
        <WorldmapSections><WorldmapSection><Name>Foret</Name></WorldmapSection></WorldmapSections></S>";
    const OBJECTIVES: &str = "<O><ObjectivePacks><ObjectivePack><ID>1</ID><Section>Foret</Section><OnTrigger>chasse</OnTrigger>
        <CompletedEvent><Delay>2</Delay><AddWorldTrigger>fini</AddWorldTrigger></CompletedEvent><Objectives>
        <Objective><ID>10</ID><Description>Loup</Description><OffTrigger>loup</OffTrigger></Objective>
        <Objective><ID>11</ID><Description>Ours</Description><OffTrigger>ours</OffTrigger>
          <OnCompleteEvent><AddWorldTrigger>miel</AddWorldTrigger></OnCompleteEvent></Objective>
        </Objectives></ObjectivePack></ObjectivePacks></O>";

    fn story() -> Story {
        Story::parse(MAPS, OBJECTIVES, "bois", BTreeSet::new())
    }

    fn event(xml: &str) -> Event {
        Event::read(Document::parse(xml).unwrap().root_element())
    }

    #[test]
    fn conditions() {
        let known = |w: &str| ["a", "b"].contains(&w);
        for (condition, expected) in [
            ("a b", true),
            ("a c", false),
            ("a !c", true),
            ("a || c", true),
            ("c || d", false),
            ("(a c) || (b !c)", true),
            ("(a !b) || (c)", false),
            ("(Walk Behind !a) || (a b) || (c)", true),
            ("", false),
        ] {
            assert_eq!(holds(condition, &known), expected, "{condition}");
        }
    }

    #[test]
    fn niveau_region_et_personnage() {
        let (mut story, mut saga) = (story(), Saga::default());
        // Le nom vient de Singleplayer.xml, casse comprise.
        assert!(story.holds(&saga, None, "Bois Foret"));
        story.run(&mut saga, &event("<E><AddSelfTrigger>brave</AddSelfTrigger></E>"), Some(7));
        assert!(story.holds(&saga, Some(7), "brave") && !story.holds(&saga, Some(8), "brave") && !story.holds(&saga, None, "brave"));
    }

    #[test]
    fn evenements() {
        let (mut story, mut saga) = (story(), Saga::default());
        let seal = event("<E><IsNotTriggered>x</IsNotTriggered><AddTrigger>x sentryoff</AddTrigger><Seal><string>porte</string></Seal></E>");
        story.run(&mut saga, &seal, None);
        let rouse = |w: &str| Deed::Rouse(w.into());
        assert_eq!(story.deeds(), [Deed::Seal("porte".into()), rouse("x"), rouse("sentryoff"), Deed::Say("off".into())]);
        // « x » est connu : une seconde fois, rien.
        story.run(&mut saga, &seal, None);
        assert!(story.deeds().is_empty());
        story.drop_level("x inconnu sentryoff");
        assert_eq!(story.deeds(), [Deed::Quell("x".into())]);
        assert!(story.local.contains("sentryoff"));
    }

    #[test]
    fn retardement() {
        let (mut story, mut saga) = (story(), Saga::default());
        story.run(&mut saga, &event("<E><Delay>1</Delay><AddWorldTrigger>tard</AddWorldTrigger></E>"), None);
        story.wait(&mut saga, 0.6);
        assert!(saga.world.is_empty());
        story.wait(&mut saga, 0.6);
        assert!(saga.world.contains("tard"));
    }

    #[test]
    fn objectifs() {
        let (mut story, mut saga) = (story(), Saga::default());
        // Avant d'être donné, un objectif ne s'accomplit pas.
        story.add(&mut saga, "loup chasse");
        assert_eq!(story.objectives(&saga), [("Loup", false), ("Ours", false)]);
        story.add_world(&mut saga, "ours");
        assert!(saga.world.contains("miel") && saga.finished.is_empty());
        story.add(&mut saga, "loup");
        assert!(saga.finished.contains(&1) && story.objectives(&saga).is_empty());
        // On quitte le niveau avant la fin du délai : il ne doit pas se perdre.
        story.wait(&mut saga, f32::INFINITY);
        assert!(saga.world.contains("fini"));
    }

    #[test]
    fn dialogue() {
        let read = |xml: &str| Talk::read(Document::parse(xml).unwrap().root_element());
        let talk = read("<D><ForceConversation>true</ForceConversation><MaxHealthPercent>90</MaxHealthPercent><AfterDialogEvent><AddTrigger>x</AddTrigger></AfterDialogEvent></D>").unwrap();
        assert_eq!((talk.forced, talk.health), (Some(20.0), (0.0, 0.9)));
        assert!(read("<D><AfterDialogEvent><TriggeredMusic>x</TriggeredMusic></AfterDialogEvent></D>").is_none());
        let idle = read("<D><Dialog>conversations\\\\a\\b</Dialog><CutScene>true</CutScene></D>").unwrap();
        assert!(idle.is_idle() && idle.scene && idle.file == "conversations/a/b");
        assert!(read("<D><AIType>NPC</AIType><AfterDialogEvent><AddTrigger>x</AddTrigger></AfterDialogEvent></D>").is_none());
    }
}
