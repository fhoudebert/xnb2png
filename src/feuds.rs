//! Qui s'en prend à qui, et qui a peur de qui (CharacterAction et CheckForCharacters d'AI.cs).
use crate::errands::{says, words};
use crate::level::{child, number as value, text as word};
use crate::physics::Vec2;
use crate::story::Gate;
use roxmltree::Node;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mood {
    /// OnFocusAIState COMBAT.
    Fight,
    /// Scared.
    Fear,
    /// ShareScared : la panique des siens le gagne.
    Panic,
}

/// Une règle de conduite envers une sorte de personnages. Le joueur est « player ».
#[derive(Clone, PartialEq, Debug)]
pub struct Feud {
    pub gate: Gate,
    /// AIType de ceux qu'elle vise, en minuscules.
    pub kinds: Vec<String>,
    pub mood: Mood,
    /// FocusDistance, puis FocusLostDistance une fois la cible choisie.
    pub within: f32,
    pub lost: f32,
    /// IgnoreWalls et ses variantes.
    pub through: bool,
    /// PlayerRange : elle ne vaut que si le joueur est aussi près.
    pub range: Option<Vec2>,
    /// IsAttacker : seulement contre qui l'a blessé.
    pub avenge: bool,
    /// AllowFriendlyFire : même dans son propre camp.
    pub kin: bool,
    /// DamageMulitply.
    pub harm: f32,
    /// Santé, de 0 à 1, entre lesquelles elle vaut.
    pub health: (f32, f32),
}

impl Feud {
    /// Celles d'une fiche ou d'une liste d'actions, dans l'ordre : la dernière l'emporte.
    /// Les conditions qui ne sont pas portées (crochetage, zones, musique...) excluent.
    pub fn list(root: Node) -> Vec<Feud> {
        const OTHERS: [&str; 15] = [
            "HasAttackers", "NoAttackers", "IsLockPicking", "IsDestroyingObjects", "IsCharging", "InHostileZone", "InThreatenZone", "isAIState", "Special_CocytusShadesFromBack",
            "MusicType", "OnInteractTime", "AttackingOwner", "MaxFocusHealthPercent", "FocusAIState", "NeededPotion",
        ];
        let read = |n: Node| {
            let mood = if word(n, "OnFocusAIState").map(str::trim) == Some("COMBAT") {
                Mood::Fight
            } else if says(n, "Scared") {
                Mood::Fear
            } else if says(n, "ShareScared") {
                Mood::Panic
            } else {
                return None;
            };
            if OTHERS.iter().any(|o| child(n, o).is_some()) {
                return None;
            }
            let number = |name, default: f32| Some(value(n, name)).filter(|v| *v != 0.0).unwrap_or(default);
            let within = number("FocusDistance", 20.0);
            let range = child(n, "PlayerRange").map(|p| (value(p, "X"), value(p, "Y")));
            Some(Feud {
                gate: Gate::read(n),
                kinds: words(n, "AIType").iter().map(|w| w.to_lowercase()).collect(),
                mood,
                within,
                lost: number("FocusLostDistance", 30.0).max(within),
                through: says(n, "IgnoreWalls") || says(n, "IgnoreWallsToFirstFind"),
                range,
                avenge: says(n, "IsAttacker"),
                kin: says(n, "AllowFriendlyFire"),
                harm: number("DamageMulitply", 1.0),
                health: (value(n, "MinHealthPercent") / 100.0, number("MaxHealthPercent", f32::MAX) / 100.0),
            })
        };
        root.descendants().filter(|n| n.has_tag_name("CharacterAction")).filter_map(read).collect()
    }

    /// `species` : les AIType de l'autre, en minuscules, séparés par des espaces.
    pub fn aims(&self, species: &str) -> bool {
        species.split_whitespace().any(|s| self.kinds.iter().any(|k| k == s))
    }

    /// Le joueur est-il assez près de `at`, et la santé `fit` convient-elle ?
    pub fn holds(&self, at: Vec2, hero: Vec2, fit: f32) -> bool {
        self.range.is_none_or(|(x, y)| (at.0 - hero.0).abs() <= x && (at.1 - hero.1).abs() <= y) && (self.health.0..=self.health.1).contains(&fit)
    }
}

/// Ce que le joueur est en train de faire, et qui peut déplaire.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Deeds {
    /// InHostileZone, IsLockPicking, IsDestroyingObjects, et HasAttackers : quelqu'un s'en prend déjà à lui.
    pub trespass: bool,
    pub picking: bool,
    pub breaking: bool,
    pub hunted: bool,
}

/// Une action qui punit un méfait : il attaque le coupable, ou le fuit.
#[derive(Clone, PartialEq, Debug)]
pub struct Crime {
    pub gate: Gate,
    /// Il faut tout ce qu'elle demande.
    pub needs: Deeds,
    pub within: f32,
    pub lost: f32,
    /// IgnoreLOS : même dans son dos ; IgnoreWalls : même à travers un mur.
    pub behind: bool,
    pub through: bool,
    pub scares: bool,
    /// DelayOnFirstSight.
    pub delay: f32,
}

impl Crime {
    pub fn list(root: Node) -> Vec<Crime> {
        const OTHERS: [&str; 10] = ["IsAttacker", "IsCharging", "NoAttackers", "isAIState", "MusicType", "OnInteractTime", "AttackingOwner", "MaxFocusHealthPercent", "FocusAIState", "NeededPotion"];
        let read = |n: Node| {
            let needs = Deeds { trespass: says(n, "InHostileZone"), picking: says(n, "IsLockPicking"), breaking: says(n, "IsDestroyingObjects"), hunted: says(n, "HasAttackers") };
            let (attacks, scares) = (says(n, "Attack"), says(n, "Scared"));
            let player = words(n, "AIType").iter().any(|w| w == "PLAYER");
            if needs == Deeds::default() || !(attacks || scares) || !player || OTHERS.iter().any(|o| child(n, o).is_some()) {
                return None;
            }
            let number = |name, default: f32| Some(value(n, name)).filter(|v| *v != 0.0).unwrap_or(default);
            let within = number("FocusDistance", 20.0);
            Some(Crime {
                gate: Gate::read(n),
                needs,
                within,
                lost: number("FocusLostDistance", 30.0).max(within),
                behind: says(n, "IgnoreLOS"),
                through: says(n, "IgnoreWalls") || says(n, "IgnoreWallsToFirstFind"),
                scares: scares && !attacks,
                delay: value(n, "DelayOnFirstSight"),
            })
        };
        root.descendants().filter(|n| n.has_tag_name("CharacterAction")).filter_map(read).collect()
    }

    pub fn punishes(&self, deeds: &Deeds) -> bool {
        let n = &self.needs;
        (!n.trespass || deeds.trespass) && (!n.picking || deeds.picking) && (!n.breaking || deeds.breaking) && (!n.hunted || deeds.hunted)
    }
}

/// La meilleure cible : la dernière règle d'abord, puis la plus proche. Chaque candidat : règle, distance, cible.
pub fn best<T: Copy>(list: impl Iterator<Item = (usize, f32, T)>) -> Option<(usize, f32, T)> {
    list.max_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punit_les_mefaits() {
        let xml = "<C><CharacterActions>
            <CharacterAction><AIType>PLAYER</AIType><InHostileZone>true</InHostileZone><FocusDistance>50</FocusDistance><FocusLostDistance>80</FocusLostDistance><DelayOnFirstSight>0.5</DelayOnFirstSight><Attack>true</Attack></CharacterAction>
            <CharacterAction><AIType>PLAYER</AIType><InHostileZone>true</InHostileZone><IsDestroyingObjects>true</IsDestroyingObjects><Scared>true</Scared></CharacterAction>
            <CharacterAction><AIType>PLAYER</AIType><IsAttacker>true</IsAttacker><Attack>true</Attack></CharacterAction>
        </CharacterActions></C>";
        let crimes = Crime::list(roxmltree::Document::parse(xml).unwrap().root_element());
        assert_eq!(crimes.len(), 2);
        let trespass = Deeds { trespass: true, ..Deeds::default() };
        assert!(crimes[0].punishes(&trespass) && !crimes[1].punishes(&trespass) && crimes[1].scares);
        assert!(crimes[1].punishes(&Deeds { breaking: true, ..trespass }) && !crimes[0].punishes(&Deeds { breaking: true, ..Deeds::default() }));
        assert_eq!((crimes[0].lost, crimes[0].delay), (80.0, 0.5));
    }

    #[test]
    fn lit_et_choisit() {
        let xml = "<C><CharacterActions>
            <CharacterAction><AIType>NPC PLAYERFRIEND</AIType><OnFocusAIState>COMBAT</OnFocusAIState><FocusDistance>50</FocusDistance><PlayerRange><X>50</X><Y>20</Y></PlayerRange></CharacterAction>
            <CharacterAction><AIType>PLAYER</AIType><OnFocusAIState>COMBAT</OnFocusAIState><HasAttackers>true</HasAttackers></CharacterAction>
            <CharacterAction><AIType>CULTIST</AIType><Scared>true</Scared></CharacterAction>
            <CharacterAction><AIType>PLAYER PLAYERFRIEND</AIType><OnFocusAIState>COMBAT</OnFocusAIState><DamageMulitply>0.7</DamageMulitply></CharacterAction>
        </CharacterActions></C>";
        let feuds = Feud::list(roxmltree::Document::parse(xml).unwrap().root_element());
        assert_eq!(feuds.iter().map(|f| f.mood).collect::<Vec<_>>(), [Mood::Fight, Mood::Fear, Mood::Fight]);
        assert!(feuds[0].aims("npc") && !feuds[0].aims("player") && feuds[2].aims("guard player") && feuds[2].harm == 0.7);
        assert!(feuds[0].holds((0.0, 0.0), (49.0, 19.0), 1.0) && !feuds[0].holds((0.0, 0.0), (0.0, 21.0), 1.0));
        // Une règle plus tardive passe avant une cible plus proche.
        assert_eq!(best([(0, 5.0, 'a'), (2, 30.0, 'b'), (2, 12.0, 'c')].into_iter()), Some((2, 12.0, 'c')));
    }
}
