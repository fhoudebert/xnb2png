//! Coups, blocage et santé : FiringLogic, Fire, WeaponHitOnCollision (CWeaponsFunc.cs),
//! DamageHit et HitShield (CFunc.cs), ramenés au corps à corps entre humains.
use crate::actors::Limb;
use crate::anim::{Animation, Pose};
use crate::character::{Skin, Timbre, Traits};
use crate::level::UNIT;
use crate::noise::{self, Bank, Noise, Throat};
use crate::objects::Class;
use crate::physics::{Kind, Polygon, Solid, Surface, Vec2, STEP};
use crate::player::{Overlay, Player};
use crate::inventory::{Lesson, Potion, Skill};
use crate::scene::Frame;
use crate::shots::Explosion;
use std::cell::Cell;

/// Difficulty : « Warrior », « Champion » et « Olympian ».
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Difficulty {
    Easy,
    #[default]
    Medium,
    Hard,
}

thread_local! {
    /// Celle de la partie en cours : les coups se règlent de partout dans le code.
    static DIFFICULTY: Cell<Difficulty> = const { Cell::new(Difficulty::Medium) };
}

pub fn difficulty() -> Difficulty {
    DIFFICULTY.get()
}

pub fn set_difficulty(to: Difficulty) {
    DIFFICULTY.set(to);
}

impl Difficulty {
    fn easy(self) -> bool {
        self == Difficulty::Easy
    }

    /// Part des coups que le joueur encaisse.
    fn taken(self) -> f32 {
        if self.easy() { 0.33 } else { 0.495 }
    }

    /// Part des coups qu'il inflige.
    fn dealt(self) -> f32 {
        if self.easy() { 1.3 } else { 1.1 }
    }

    /// Lenteur des adversaires à armer leurs coups.
    pub fn foe_charge(self) -> f32 {
        if self.easy() { 0.5 } else { 0.75 }
    }
}
/// ScreenManager.WeaponMaxPush.
const MAX_PUSH: f32 = 20000.0;
/// CharacterClass.HealthRechargeMax et HealthRechargeTimeAfterHit.
pub const RECHARGE_MAX: f32 = 50.0;
const RECHARGE_DELAY: f32 = 8.0;
/// OnFireTime et NextFireBurn : trois secondes de flammes, cinq points par seconde.
const BURN_TIME: f32 = 3.0;
const BURN_DAMAGE: f32 = 5.0;
const STAMINA_USE: f32 = 0.1;
const STAMINA_RECHARGE: f32 = 0.003;

/// Champs de GameObjectClass utiles au corps à corps.
#[derive(Clone)]
pub struct Weapon {
    pub damage: f32,
    /// Famille d'armes, pour les leçons.
    pub skill: Option<Skill>,
    push: f32,
    charge: f32,
    throw_charge: f32,
    release: f32,
    /// NoRelease : le coup ne dure pas après l'impact.
    no_release: bool,
    /// Durée du mouvement : estoc, vers le haut, vers le bas.
    strike: [f32; 3],
    /// Côté du coup quand aucune direction n'est tenue.
    side: Side,
    hit_size: Vec2,
    /// WeaponHitOffset, en pixels.
    hit_offset: f32,
    bone: String,
    bone_rotation: f32,
    shield_damage: f32,
    /// Multiplie les dégâts d'un coup porté dans le dos.
    unaware: f32,
    /// FireHit : ceux qu'il touche prennent feu.
    fire: bool,
    no_interrupt: bool,
    /// IgnorePotions : la lance de Diomède perce la protection des dieux.
    pub godsbane: bool,
    /// AIRangeMin et AIRangeMax : d'où un adversaire frappe.
    pub near: f32,
    pub reach: f32,
    /// AI_RunPassTime : une bête qui a mordu continue sa course.
    pub run_past: f32,
    /// AIRangeThrowMax.
    pub throw_reach: f32,
    pub hands: bool,
    /// Peut être lancée ou tirée.
    pub throwable: bool,
    /// Ne sert qu'à lancer ou à tirer : arc, fronde, javelot, bombe.
    pub ranged: bool,
    /// Tout le torse suit la visée (arc).
    full_torso: bool,
    /// Visée de départ : une bombe se lance en cloche.
    loft: f32,
    /// SoundClass et HitSoundClass : ce qu'elle fait entendre, en l'air et au choc.
    sound: String,
    pub clash: String,
    /// HitEffect SOFT.
    soft: bool,
    /// CharacterAttackSound : le cri de qui s'en sert.
    shout: Option<String>,
}

impl Weapon {
    /// Vitesse de charge d'un tir.
    pub fn throw_pace(&self) -> f32 {
        self.throw_charge
    }

    /// Stat_Damage et Stat_ChargeMultiply : la leçon ne change ni la poussée ni la force contre les murs.
    pub fn train(&mut self, lesson: &Lesson) {
        self.damage *= 1.0 + lesson.damage;
        self.push /= 1.0 + lesson.damage;
        self.charge *= 1.0 + lesson.charge;
        self.throw_charge *= 1.0 + lesson.charge;
    }

    pub fn read(class: &Class) -> Self {
        let n = |name, default| class.number(name).unwrap_or(default);
        let scale = n("WeaponHitScale", 1.0);
        Weapon {
            damage: n("MaxDamage", 0.0),
            skill: Skill::read(class),
            push: n("PushMultiply", 1.0),
            charge: n("ChargeUpMultiply", 1.0),
            throw_charge: n("ChargeUpMultiplyThrow", 1.0),
            release: n("ReleaseMultiply", 1.0),
            no_release: class.flag("NoRelease"),
            strike: [n("StrikeTime", 0.1), n("StrikeTimeUp", 0.2), n("StrikeTimeDown", 0.2)],
            side: if class.flag("DownMelee") {
                Side::Down
            } else if class.flag("UpMelee") {
                Side::Up
            } else {
                Side::Thrust
            },
            hit_size: (n("WeaponHitScaleY", 1.0), 2.0 * scale),
            hit_offset: n("WeaponHitOffset", 0.0),
            bone: class.text("BoneName").unwrap_or("weapon").to_string(),
            bone_rotation: n("BoneRotationOffset", 0.0),
            shield_damage: n("ShieldDamageMultiply", 1.0),
            unaware: n("UnawareMultiplier", 1.0),
            fire: class.flag("FireHit"),
            no_interrupt: class.flag("NoChargeInterupt"),
            godsbane: class.flag("AresHit"),
            near: n("AIRangeMin", 4.0),
            reach: n("AIRangeMax", 6.0),
            run_past: n("AI_RunPassTime", 0.0),
            throw_reach: n("AIRangeThrowMax", 30.0),
            hands: class.flag("Hands"),
            throwable: class.flag("Solid") && !class.flag("NotThrowable") && !class.flag("Hands"),
            ranged: matches!(class.text("WeaponAIType"), Some("THROW" | "CARRYITEM")),
            full_torso: class.flag("FullTorsoRotate"),
            loft: if class.number("ExplodeSize").is_some() { 0.45 } else { 0.03 },
            sound: class.text("SoundClass").unwrap_or("").to_string(),
            clash: class.text("HitSoundClass").unwrap_or("").to_string(),
            soft: class.text("HitEffect") == Some("SOFT"),
            shout: class.text("CharacterAttackSound").filter(|s| !s.is_empty()).map(str::to_string),
        }
    }
}

impl Default for Weapon {
    /// Hands/hands.xml.
    fn default() -> Self {
        Weapon {
            damage: 5.0,
            skill: None,
            push: 1.0,
            charge: 4.0,
            throw_charge: 1.0,
            release: 1.0,
            no_release: true,
            strike: [0.1, 0.2, 0.2],
            side: Side::Thrust,
            hit_size: (1.0, 1.0),
            hit_offset: -15.0,
            bone: "hand-b".to_string(),
            bone_rotation: 0.0,
            shield_damage: 1.0,
            unaware: 1.0,
            fire: false,
            no_interrupt: true,
            godsbane: false,
            near: 0.25,
            reach: 5.0,
            run_past: 0.0,
            throw_reach: 0.0,
            hands: true,
            throwable: false,
            ranged: false,
            full_torso: false,
            loft: 0.0,
            sound: String::new(),
            clash: "Punch".to_string(),
            soft: true,
            shout: None,
        }
    }
}

/// ShieldSize, avec la fraction du demi-tour avant qu'il couvre.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Cover {
    Small,
    Medium,
    Large,
}

impl Cover {
    pub fn read(class: &Class) -> Option<Self> {
        match class.text("ShieldSize")? {
            "SMALL" => Some(Cover::Small),
            "MEDIUM" => Some(Cover::Medium),
            "LARGE" => Some(Cover::Large),
            _ => None,
        }
    }

    /// FX_ShieldHit.
    fn ring(self) -> &'static str {
        if self == Cover::Small { "FX_ShieldHit_Wood" } else { "FX_ShieldHit_Metal" }
    }

    fn cone(self) -> f32 {
        std::f32::consts::FRAC_PI_2
            * match self {
                Cover::Small => 0.33,
                Cover::Medium => 0.66,
                Cover::Large => 1.0,
            }
    }
}

/// Bouclier porté et ce qu'il peut encore encaisser.
#[derive(Clone, Copy, Debug)]
pub struct Guard {
    pub cover: Cover,
    pub strength: f32,
    pub full: f32,
    /// MirrorShield : il renvoie les traits.
    pub mirror: bool,
}

/// Vrai si un impact en `point` tombe dans le cône couvert par le bouclier levé.
pub fn covered(cover: Cover, center: Vec2, facing_left: bool, point: Vec2) -> bool {
    let (x, y) = (point.0 - center.0, point.1 - center.1);
    let front = if facing_left { -x } else { x };
    let length = x.hypot(y);
    length > 0.0 && (front / length).clamp(-1.0, 1.0).acos() < cover.cone()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Thrust,
    Up,
    Down,
}

impl Side {
    fn name(self) -> &'static str {
        match self {
            Side::Thrust => "meleethrust",
            Side::Up => "meleeup",
            Side::Down => "meleedown",
        }
    }
}

/// Commandes de combat d'un pas.
#[derive(Clone, Copy, Default)]
pub struct Wants {
    /// La touche d'attaque vient d'être enfoncée.
    pub attack: bool,
    pub shield: bool,
    pub up: bool,
    pub down: bool,
    /// La touche de lancer (ou d'attaque, avec un arc) vient d'être enfoncée.
    pub throw: bool,
    /// La touche est tenue : le trait part au relâchement.
    pub hold: bool,
    /// Regard (souris), même angle : il oriente la tête et le torse, coups compris.
    pub look: Option<f32>,
    /// Visée imposée, en radians au-dessus de l'horizontale ; sinon Haut et Bas l'ajustent.
    pub aim: Option<f32>,
    /// Sur un mur, les mains sont prises.
    pub climbing: bool,
}

/// Pose évaluée d'un personnage : corps entier et haut du corps superposé.
pub struct Stance<'a> {
    pub main: Frame<'a>,
    pub blend: Option<Frame<'a>>,
}

/// Animations chargées, avec leur nom.
#[derive(Clone, Copy)]
pub struct Moves<'a> {
    pub anims: &'a [Animation],
    pub names: &'a [&'static str],
}

impl Moves<'_> {
    pub fn find(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| *n == name)
    }

    /// `base-<style>` si elle existe, sinon `base`.
    pub fn styled(&self, base: &str, style: &str) -> Option<usize> {
        let own = (!style.is_empty()).then(|| self.find(&format!("{base}-{style}"))).flatten();
        own.or_else(|| self.find(base))
    }

    pub fn duration(&self, name: &str) -> f32 {
        self.find(name).map_or(0.0, |i| self.anims[i].duration())
    }
}

/// Position et angle de la zone qui frappe.
#[derive(Clone, Copy)]
struct Edge {
    center: Vec2,
    rotation: f32,
}

/// Une cible déjà touchée par le coup en cours.
struct Struck {
    target: usize,
    pushed: f32,
}

pub struct Death {
    pub at: f32,
    /// Animation de chute : en avant ou en arrière.
    pub fall: &'static str,
    settled: bool,
}

/// Ce qu'un coup a fait à sa cible.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Outcome {
    /// Coup déjà compté : la cible est seulement poussée.
    Pushed,
    Blocked,
    /// Renvoyé par un bouclier miroir.
    Mirrored,
    Hurt,
    Killed,
}

pub struct Fighter<'a> {
    moves: Moves<'a>,
    /// Où il est, pour ce qu'on entend de lui ; sa voix, et s'il a la tête sous l'eau.
    pub at: Vec2,
    pub throat: u32,
    timbre: Timbre,
    pub muffled: bool,
    next_moan: f32,
    /// KeyframeTrigger de ce pas : un pied qui se pose, un grognement...
    pub stepped: Option<&'a str>,
    fearless: bool,
    overlay: Option<Overlay<'a>>,
    pub time: f32,
    pub health: f32,
    pub max_health: f32,
    recharge: f32,
    pub stamina: f32,
    /// CurrentCharge : 0 au repos, le coup part à 1.
    pub charge: f32,
    /// Ralentit la charge (difficulté).
    pub charge_speed: f32,
    side: Side,
    /// Le coup en cours est un lancer.
    throwing: bool,
    aim: f32,
    /// Inclinaison du torse, qui suit la visée.
    tilt: f32,
    /// Points d'armure, entamés avant la santé, et leur plafond.
    pub armor: f32,
    pub max_armor: f32,
    /// Geste en cours quand il se sert d'un objet.
    gesture: &'static str,
    /// Inclinaison propre à la tête.
    nod: f32,
    /// Fin d'effet de chaque fiole : vigueur, alacrité, égide (ordre de Potion).
    potions: [f32; 3],
    /// Charge du trait qui vient de partir.
    pub loosed: Option<f32>,
    strike_until: f32,
    release_until: f32,
    pub striking: bool,
    struck: Vec<Struck>,
    /// Vivants touchés par le coup en cours : deux au plus.
    struck_alive: u32,
    wall_struck: bool,
    /// Le coup en cours a déjà ébranlé un mur cassable.
    battered: bool,
    /// Le coup porte, même arrêté par un mur.
    swinging: bool,
    edge: Option<Edge>,
    last_edge: Option<Edge>,
    pub shield_up: bool,
    stunned_until: f32,
    recover_until: f32,
    drink_until: f32,
    /// Geste du haut du corps de celui qui parle.
    pub speech: Option<usize>,
    next_stamina: f32,
    next_health: f32,
    next_flinch: f32,
    pub last_hit: f32,
    /// HitRotate : recul du torse.
    recoil: f32,
    /// ShowHealthAlpha : la barre au-dessus d'un adversaire s'efface.
    pub shown: f32,
    escape: Option<f32>,
    /// C'est le joueur.
    pub hero: bool,
    burn_until: f32,
    next_burn: f32,
    /// Entravé par un piège, il ne peut que marcher.
    snared_until: f32,
    /// FULLSHIELD posé par un scénario ; et si une arme faite pour cela l'a percé.
    pub warded: bool,
    pub pricked: bool,
    /// Ce qu'il porte à bout de bras (InHandAnimation).
    pub carries: Option<usize>,
    pub death: Option<Death>,
}

impl<'a> Fighter<'a> {
    pub fn new(moves: Moves<'a>, traits: &Traits) -> Self {
        Fighter {
            moves,
            at: (0.0, 0.0),
            throat: noise::throat(),
            timbre: traits.timbre.clone(),
            muffled: false,
            next_moan: 0.0,
            stepped: None,
            fearless: traits.fearless,
            overlay: None,
            time: 0.0,
            health: traits.health * traits.start,
            max_health: traits.health,
            recharge: traits.recharge,
            stamina: 1.0,
            charge: 0.0,
            charge_speed: 1.0,
            side: Side::Thrust,
            throwing: false,
            aim: 0.0,
            tilt: 0.0,
            armor: 0.0,
            max_armor: 0.0,
            gesture: "torso-item-drink",
            nod: 0.0,
            potions: [0.0; 3],
            loosed: None,
            strike_until: 0.0,
            release_until: 0.0,
            striking: false,
            struck: vec![],
            struck_alive: 0,
            wall_struck: false,
            battered: false,
            swinging: false,
            edge: None,
            last_edge: None,
            shield_up: false,
            stunned_until: 0.0,
            recover_until: 0.0,
            drink_until: 0.0,
            speech: None,
            next_stamina: 0.0,
            next_health: 0.0,
            next_flinch: 0.0,
            last_hit: f32::MIN,
            recoil: 0.0,
            shown: 0.0,
            escape: None,
            hero: false,
            burn_until: 0.0,
            next_burn: 0.0,
            snared_until: 0.0,
            warded: false,
            pricked: false,
            carries: None,
            death: None,
        }
    }

    pub fn alive(&self) -> bool {
        self.death.is_none()
    }

    fn voice(&self, bank: Bank, name: String, polite: bool) {
        noise::push(Noise::Cue { bank, names: vec![name], at: Some(self.at), throat: Some(Throat { id: self.throat, polite }) });
    }

    /// Engine.PlayCharacterSound. Le jeu prévoit des cris de blessé (Injured), mais cherche un nom que la banque n'a pas.
    fn cry(&self, what: &str) {
        if self.muffled {
            return;
        }
        let Timbre { dialog, classes, .. } = &self.timbre;
        if !dialog.is_empty() && !matches!(what, "Wake" | "Jump") {
            if what.contains("Charge") || (dialog == "shade" && what != "Hurt") {
                return;
            }
            let strikes = what.contains("Attack") || what.contains("Throw");
            if strikes && dialog == "artemis" {
                return;
            }
            let who = if dialog == "apollo-guard" && self.throat % 2 == 1 { "apollo-guard2" } else { dialog };
            self.voice(Bank::Voices, format!("{who}-{}", if strikes { "Attack" } else { what }), false);
        } else if let Some(class) = classes.get(self.throat as usize % classes.len().max(1)) {
            self.voice(Bank::Vocals, format!("VO_Generic_{class}_{what}"), what != "Death");
        }
    }

    /// Engine.PlayCombatSound.
    fn swish(&self, arms: &Weapon, what: &str) {
        noise::first(vec![format!("Combat_Weapon_{}_{what}", arms.sound), format!("Combat_Weapon_Generic_{what}")], self.at);
    }

    fn is(&self, name: &str) -> bool {
        self.timbre.file.contains(name)
    }

    /// Il a mal : chaque espèce se plaint à sa façon.
    fn moan(&mut self) {
        let pain = if self.timbre.kind == "UNGULATE" { 5.0 } else { self.timbre.pain };
        if self.next_moan > self.time {
            return;
        }
        self.next_moan = self.time + pain;
        match self.timbre.kind.as_str() {
            "UNGULATE" if self.is("horse") => self.voice(Bank::Vocals, "VO_Horse_Neigh_07".into(), true),
            "DOG" if self.is("direwolf") => self.voice(Bank::Vocals, "Creature_Direwolf_Growl".into(), true),
            "DOG" if self.is("lion") => self.voice(Bank::Vocals, "Creature_Lion_Hurt".into(), true),
            "DOG" if self.is("chimera") => self.voice(Bank::Vocals, "Creature_Chimera_Growl".into(), true),
            "DOG" => self.voice(Bank::Effects, "Creature_Wolf_Hurt".into(), true),
            _ => self.cry("Hurt"),
        }
    }

    /// Son dernier cri, ou le fracas d'une sentinelle.
    fn last_cry(&self) {
        let (bank, name) = match self.timbre.kind.as_str() {
            "SENTRY" => return noise::cue("FX_Sentry_Break", self.at),
            "VERMIN" => (Bank::Effects, "Creature_Critter_DeathSqueak"),
            "BIRD" if self.is("hawk") => (Bank::Effects, "Creature_Hawk_Death"),
            "BIRD" => (Bank::Effects, "Creature_Bird_DeathChirp"),
            "DOG" if self.is("lion") => (Bank::Vocals, "Creature_Lion_Death"),
            "DOG" if self.is("chimera") => (Bank::Vocals, "Creature_Chimera_Death"),
            "DOG" => (Bank::Effects, "Creature_Wolf_Death"),
            _ if self.is("skeleton") => return noise::cue("Creature_Skeleton_BreakApart", self.at),
            _ => return self.cry("Death"),
        };
        self.voice(bank, name.into(), false);
    }

    /// Il saute, d'un sol ou d'un mur.
    pub fn leap(&self, from: Surface) {
        noise::cue(
            match from {
                _ if self.is("horse") => "FS_Horse_Jump_01",
                Surface::Grass => "FS_Grass_Jump",
                Surface::Shallow => "FS_Shallows_Jump",
                Surface::Hard => "Movement_FS_Generic_Jump",
            },
            self.at,
        );
        self.cry("Jump");
    }

    /// Il touche terre à cette vitesse.
    pub fn land(&self, speed: f32, on: Surface) {
        if speed > 25.0 && !self.muffled {
            noise::cue(
                match on {
                    _ if self.is("horse") => "FS_Horse_Land",
                    Surface::Grass => "FS_Grass_Land",
                    Surface::Shallow => "FS_Shallows_Land",
                    Surface::Hard => "Movement_FS_Generic_Land",
                },
                self.at,
            );
        }
    }

    /// CFunc.KeyframeTriggers : ce qu'une image de son animation fait entendre. `on` n'est cherché que s'il le faut.
    pub fn tread(&mut self, on: impl FnOnce() -> Surface) {
        let Some(what) = self.stepped.take() else { return };
        let beast = |names: [&'static str; 3]| if self.is("chimera") { names[0] } else if self.is("lion") { names[1] } else { names[2] };
        let name = match what {
            "swim" => "FX_Swimming_Underwater",
            "fall" => "Movement_Collapse",
            "hang" => "FS_Overhang",
            "giantwalk" | "giantrun" => if self.timbre.scale < 1.5 { "FS_Cyclops_Small" } else { "FS_Cyclops" },
            "deerwalk" => if self.is("horse") { "FS_Horse_Walk" } else { "Creature_Deer_FS_Walk" },
            "deerrun" => if self.is("horse") { "FS_Horse_Run" } else { "Creature_Deer_FS_Run" },
            "critterrun" => "Creature_Critter_FS_Walk",
            "spiderrun" => "Creature_Spider_Walk",
            "hammer" | "hammerheal" => "FX_BlacksmithHammer",
            "pestle" => "FX_Apothecary_PestleMortar",
            "riprock" => "FX_GiantBoulder_PickUp",
            "divine-explode" | "divinerise" => "FX_Magic_EvilSpell",
            "goddeath" => return noise::flat("FX_GodDeath"),
            "giant-torsodown" if self.timbre.scale >= 1.2 => "giant_knee_ground",
            "giant-kneedown" if self.timbre.scale >= 1.2 => "giant_torso_ground",
            "howl" => return self.voice(Bank::Vocals, beast(["Creature_Chimera_Intro", "Creature_Lion_Growl", "Creature_Direwolf_Growl"]).into(), true),
            "lunge-attack" => return self.voice(Bank::Vocals, beast(["Creature_Chimera_Bite", "Creature_Lion_Bite", "Creature_Direwolf_Attack_NoBite"]).into(), true),
            "wolfrun" | "wolfwalk" => {
                let soft = self.is("chimera") || self.is("direwolf") || on() == Surface::Grass;
                match (what == "wolfrun", soft) {
                    (true, true) => "Creature_Wolf_Run",
                    (true, false) => "FS_Dog_RunConcrete",
                    (false, true) => "Creature_Wolf_Walk",
                    (false, false) => "FS_Dog_WalkConcrete",
                }
            }
            "run" | "run-back" | "walk" | "climb" => {
                let ground = match on() {
                    Surface::Grass => "FS_Grass",
                    Surface::Shallow => "FS_Shallows",
                    Surface::Hard => "Movement_FS_Generic",
                };
                let gait = match what {
                    "run" => "RunForward",
                    "run-back" => "RunBackward",
                    _ => "Walk",
                };
                if what == "climb" {
                    noise::cue("FS_Overhang", self.at);
                }
                return noise::cue(format!("{ground}_{gait}"), self.at);
            }
            _ => return,
        };
        noise::cue(name, self.at);
    }

    /// Frappe, charge ou garde : le personnage marche au lieu de courir (AttackWalk).
    pub fn busy(&self) -> bool {
        self.charge > 0.0 || self.release_until > self.time || self.shield_up
    }

    /// Ni étourdi, ni en plein coup : il peut rouler (AnimReleaseTime).
    pub fn nimble(&self) -> bool {
        self.alive() && [self.stunned_until, self.release_until, self.recover_until, self.drink_until].iter().all(|t| *t <= self.time)
    }

    /// Il renonce au coup qu'il préparait et baisse la garde.
    pub fn drop_guard(&mut self) {
        (self.charge, self.shield_up, self.overlay) = (0.0, false, None);
    }

    /// Visée, tant que le lancer se prépare.
    pub fn aiming(&self) -> Option<f32> {
        (self.throwing && self.charge > 0.0).then_some(self.aim)
    }

    pub fn angle(&self) -> f32 {
        self.aim
    }

    /// L'arme vient de quitter la main.
    pub fn empty_handed(&self) -> bool {
        self.throwing && self.release_until > self.time
    }

    fn charge_multiply(&self, arms: &Weapon) -> f32 {
        (if self.throwing { arms.throw_charge } else { arms.charge }) * self.charge_speed * (self.stamina * 2.0).clamp(0.0, 1.0) * if self.under(Potion::Dexterity) { 1.25 } else { 1.0 }
    }

    /// Secondes d'effet qui restent à une fiole.
    pub fn left(&self, potion: Potion) -> f32 {
        (self.potions[potion as usize] - self.time).max(0.0)
    }

    pub fn under(&self, potion: Potion) -> bool {
        self.left(potion) > 0.0
    }

    /// PotionsInUse : deux fioles pareilles ajoutent leurs durées.
    pub fn enchant(&mut self, potion: Potion, seconds: f32) {
        self.potions[potion as usize] = self.time + self.left(potion) + seconds;
    }

    /// La vigueur le quitte.
    pub fn sober(&mut self) {
        self.potions[Potion::Power as usize] = 0.0;
    }

    /// Force des coups : la vigueur double les dégâts et triple la poussée.
    fn might(&self) -> (f32, f32) {
        if self.under(Potion::Power) { (2.0, 3.0) } else { (1.0, 1.0) }
    }

    /// Se sert de ce qu'il tient (UseAnimation) ; false si les mains sont prises.
    pub fn handle(&mut self, gesture: &'static str) -> bool {
        let free = self.alive() && !self.busy() && self.drink_until <= self.time;
        if free {
            self.gesture = gesture;
            self.drink_until = self.time + self.moves.duration(gesture);
        }
        free
    }

    /// Possède désormais `max` points d'armure au plus ; une pièce neuve arrive entière.
    pub fn outfit(&mut self, max: f32) {
        self.armor += (max - self.max_armor).max(0.0);
        self.max_armor = max;
    }

    /// Retiré du jeu, sans mourir : ni vivant, ni visible.
    pub fn retire(&mut self) {
        self.death = Some(Death { at: f32::MIN, fall: "death-quick01", settled: true });
    }

    /// Le cri de l'effort : celui de l'arme, ou le sien.
    fn shout(&self, arms: &Weapon, what: &str) {
        match &arms.shout {
            Some(own) => self.voice(Bank::Vocals, own.clone(), true),
            None => self.cry(what),
        }
    }

    /// Une morsure : le coup part sans charge (NoCharge), et dure au moins le temps d'atteindre la proie.
    pub fn bite(&mut self, arms: &Weapon, speed: f32) {
        let until = self.time + arms.strike[0].max((arms.reach / speed.max(1.0)).min(0.7));
        (self.strike_until, self.release_until) = (until, until);
        (self.struck_alive, self.wall_struck, self.battered) = (0, false, false);
        self.struck.clear();
        if arms.shout.is_some() {
            self.shout(arms, "AttackLight");
        }
    }

    /// Secondes de flammes qui restent ; None s'il ne brûle pas.
    pub fn burning(&self) -> Option<f32> {
        Some(self.burn_until - self.time).filter(|left| *left > 0.0)
    }

    pub fn snare(&mut self, seconds: f32) {
        self.snared_until = self.time + seconds;
    }

    pub fn snared(&self) -> bool {
        self.snared_until > self.time
    }

    /// Un coup vient d'interrompre ce qu'il faisait.
    pub fn shaken(&self) -> bool {
        self.recover_until > self.time || !self.alive()
    }

    /// Brûle un pas de plus. Le feu ne tue pas le joueur (NoPlayerDeath).
    pub fn burn(&mut self, traits: &Traits, facing_left: bool, player: bool) {
        if self.burning().is_none() || self.next_burn > self.time || !self.alive() {
            return;
        }
        self.next_burn = self.time + 1.0;
        if self.under(Potion::Ward) || self.warded || traits.no_damage {
            return;
        }
        self.shown = 2.0;
        let dies = self.suffer(BURN_DAMAGE * if player { difficulty().taken() } else { 1.0 }, false, traits, player, false);
        if player {
            self.health = self.health.max(1.0);
        } else if dies {
            self.die(facing_left, facing_left);
        }
    }

    /// L'eau éteint les flammes.
    pub fn douse(&mut self) {
        self.burn_until = self.burn_until.min(self.time);
    }

    /// Une blessure que rien ne pare (CFunc.Hit sans assaillant). `deadly` : le joueur peut en mourir.
    pub fn sear(&mut self, damage: f32, traits: &Traits, deadly: bool, facing_left: bool) {
        if !self.alive() || self.under(Potion::Ward) || traits.no_damage {
            return;
        }
        self.shown = 2.0;
        let dies = self.suffer(damage * difficulty().taken(), false, traits, true, false);
        if !deadly {
            self.health = self.health.max(1.0);
        } else if dies {
            self.die(facing_left, facing_left);
        }
    }

    /// Prend feu pour ce temps.
    pub fn ignite(&mut self, seconds: f32) {
        self.burn_until = self.burn_until.max(self.time + seconds);
    }

    /// Il tombe vers la gauche ou vers la droite, en avant ou en arrière selon son regard.
    pub fn die(&mut self, to_left: bool, facing_left: bool) {
        self.health = 0.0;
        self.last_cry();
        self.death = Some(Death { at: self.time, fall: if to_left == facing_left { "death-quick01" } else { "death-quick02" }, settled: false });
    }

    /// CFunc.ResetFiring.
    fn interrupt(&mut self) {
        self.charge = 0.0;
        self.release_until = 0.0;
        self.strike_until = 0.0;
        self.drink_until = 0.0;
        self.recover_until = self.time + 0.15;
    }

    /// Boit un nectar ; false si les mains sont prises.
    pub fn drink(&mut self, heal: f32) -> bool {
        if self.health >= self.max_health || !self.handle("torso-item-drink") {
            return false;
        }
        self.health += heal;
        self.shown = 1.0;
        true
    }

    /// Un pas : charge, frappe, garde, puis le haut du corps à montrer.
    /// `main` : animation du corps, d'où part la superposition.
    pub fn act(&mut self, wants: Wants, arms: &Weapon, style: &str, guarded: bool, main: &Player<'a>) {
        self.time += STEP;
        self.striking = false;
        self.shown = (self.shown - 0.015).max(0.0);
        self.recoil = (self.recoil - 0.05).max(0.0);
        if !self.alive() {
            self.overlay = None;
            self.shield_up = false;
            return;
        }
        if self.next_stamina < self.time && self.stamina < 1.0 {
            self.stamina += STAMINA_RECHARGE;
        }
        let mends = !(self.hero && difficulty() == Difficulty::Hard);
        if mends && self.next_health < self.time && self.health < RECHARGE_MAX.min(self.max_health) {
            self.health += self.recharge;
        }
        // Ce qui dépasse le plafond s'effrite peu à peu.
        let excess = self.armor - self.max_armor;
        if excess >= 1.0 {
            self.armor -= if excess > 30.0 { excess * 0.00075 } else { 0.025 };
        }
        if self.health >= 5.0 {
            self.escape = None;
        }
        if wants.climbing {
            self.charge = 0.0;
        }
        let stunned = self.stunned_until > self.time;
        let releasing = self.release_until > self.time;
        let drinking = self.drink_until > self.time;
        let free = !stunned && !releasing && !drinking && !wants.climbing && self.recover_until <= self.time;
        let throws = wants.throw && arms.throwable;
        let begins = free && (wants.attack || throws) && self.charge == 0.0;
        // Attaquer abaisse le bouclier ; il ne se relève qu'après le coup.
        let shielding = wants.shield && guarded && !stunned && !drinking && !releasing && !wants.climbing && self.charge == 0.0 && !begins;
        if begins {
            self.cry(if self.stamina < 0.8 { "ChargeHeavy" } else { "ChargeLight" });
            self.swish(arms, if throws { "ChargeThrow" } else { "Charge" });
            self.throwing = throws;
            self.aim = arms.loft;
            self.side = match (wants.up, wants.down) {
                (true, _) => Side::Up,
                (_, true) => Side::Down,
                _ => arms.side,
            };
        }
        let gesture = if self.throwing { "throw" } else { self.side.name() };
        let charge_name = format!("torso-{gesture}-charge");
        let release_name = format!("torso-{gesture}-release");
        let active = self.charge > 0.0 || releasing;
        if self.throwing && active {
            let turn = f32::from(i8::from(wants.up) - i8::from(wants.down));
            self.aim = wants.aim.map_or_else(|| (self.aim + turn * 1.6 * STEP).clamp(-1.3, 1.45), |a| a.clamp(-1.55, 1.55));
        }
        let lean = if self.throwing && active { self.aim * if arms.full_torso { 1.0 } else { 0.55 } } else { wants.look.unwrap_or(0.0) * 0.55 };
        // Human.cs : la tête suit le regard plus que le torse.
        self.nod += (wants.look.unwrap_or(0.0) * 0.45 - self.nod) * 0.25;
        self.tilt += (lean - self.tilt) * 0.25;
        let charge_anim = self.moves.styled(&charge_name, style);
        if begins || (free && self.charge > 0.0) {
            let progress = self.overlay.as_ref().filter(|o| o.settled().is_some() && o.settled() == charge_anim).map_or(0.1, Overlay::progress);
            self.charge = progress.clamp(0.1, 1.0);
        }
        let mut strike_time = 0.1;
        if self.throwing && self.charge >= 0.75 && !wants.hold {
            let after = self.moves.duration("torso-throw-release") / arms.release;
            self.release_until = self.time + after;
            self.stamina = (self.stamina - STAMINA_USE).max(0.0);
            self.next_stamina = self.time + 1.0;
            self.loosed = Some(self.charge);
            self.swish(arms, "Throw");
            self.shout(arms, "Throw");
            self.charge = 0.0;
        } else if self.charge >= 1.0 && !self.throwing {
            // Fire : ForceFullChargeFire, le coup part de lui-même une fois chargé.
            strike_time = match self.side {
                Side::Thrust => arms.strike[0],
                Side::Up => arms.strike[1],
                Side::Down => arms.strike[2],
            };
            let after = if arms.no_release { 0.1 } else { self.moves.duration("torso-meleethrust-release") / arms.release };
            self.strike_until = self.time + strike_time;
            self.release_until = self.strike_until + after;
            self.stamina = (self.stamina - STAMINA_USE).max(0.0);
            self.next_stamina = self.time + 1.0;
            self.charge = 0.0;
            self.swish(arms, "Attack");
            self.shout(arms, if self.stamina < 0.5 { "AttackHeavy" } else { "AttackLight" });
            if self.timbre.kind == "GIANT" && self.timbre.scale > 1.2 {
                noise::cue("FX_GiantCombatSwish", self.at);
            }
            self.struck.clear();
            self.struck_alive = 0;
            self.wall_struck = false;
            self.battered = false;
        }
        self.striking = self.strike_until > self.time;
        // Priorités de HumanAnimation : étourdi, garde, charge, frappe.
        let (wanted, duration) = if stunned {
            (self.moves.find("torso-blockstun"), 0.1)
        } else if drinking {
            (self.moves.find(self.gesture), 0.1)
        } else if shielding {
            (self.moves.find("torso-shield-block"), 0.1)
        } else if self.charge > 0.0 {
            (charge_anim, 0.1)
        } else if self.release_until > self.time {
            (self.moves.styled(&release_name, style), strike_time)
        } else if self.burning().is_some() && !self.fearless {
            (self.moves.find("torso-onfire"), 0.2)
        } else if self.speech.is_some() {
            (self.speech, 0.15)
        } else if self.carries.is_some() {
            (self.carries, 0.15)
        } else {
            (None, 0.0)
        };
        match (wanted, &mut self.overlay) {
            (Some(target), Some(o)) => o.request(target, duration),
            (Some(target), None) => self.overlay = Some(Overlay::new(main, target, duration)),
            // HumanAnimationRemoveBlended : retour en 0,5 s.
            (None, Some(o)) => o.release(0.5),
            (None, None) => {}
        }
        self.shield_up = shielding && self.overlay.as_ref().and_then(Overlay::settled) == self.moves.find("torso-shield-block");
    }

    /// Au premier pas de la chute, évite de tomber à travers un mur si l'autre côté est libre.
    pub fn choose_fall(&mut self, center: Vec2, facing_left: bool, solids: &[Solid]) -> Option<&'static str> {
        let death = self.death.as_mut()?;
        if !std::mem::replace(&mut death.settled, true) {
            let front = if facing_left { -1.0 } else { 1.0 };
            let blocked = |way: f32| {
                let end = (center.0 + way * 8.0, center.1);
                solids.iter().any(|s| s.opaque() && s.shape.crossed(center, end))
            };
            let (forward, back) = (blocked(front), blocked(-front));
            if forward != back {
                death.fall = if forward { "death-quick02" } else { "death-quick01" };
            }
        }
        Some(death.fall)
    }

    /// Avance les deux animations d'un pas et renvoie la pose.
    pub fn advance(&mut self, main: &mut Player<'a>, pace: f32, arms: &Weapon) -> Stance<'a> {
        let (animation, k, mut local) = main.update_at(STEP, pace);
        self.stepped = main.trigger.take();
        let speed = if self.charge > 0.0 { self.charge_multiply(arms) } else { 1.0 };
        let blend = self.overlay.as_mut().and_then(|o| o.update(STEP, speed, (animation, k, &local)));
        if blend.is_none() {
            self.overlay = None;
        }
        let recoil = self.recoil + self.tilt;
        let nod = self.nod;
        let lean = |anim: &Animation, k: usize, local: &mut [Pose]| {
            if let Some(i) = anim.keyframes[k].bones.iter().position(|b| b.name == "torso") {
                local[i].rotation -= recoil;
            }
            if let Some(i) = anim.keyframes[k].bones.iter().position(|b| b.name == "head") {
                local[i].rotation -= nod;
            }
        };
        lean(animation, k, &mut local);
        Stance {
            main: Frame { anim: animation, k, poses: animation.world(k, &local) },
            blend: blend.map(|(anim, k, mut local)| {
                lean(anim, k, &mut local);
                Frame { anim, k, poses: anim.world(k, &local) }
            }),
        }
    }

    /// Place la zone de frappe au bout de l'arme (ShotPosition puis WeaponHitBodyUpdate).
    pub fn aim(&mut self, limbs: &[Limb], arms: &Weapon, center: Vec2, solids: &[Solid]) {
        self.at = center;
        self.last_edge = self.edge.take();
        self.swinging = self.striking;
        if self.charge == 0.0 && self.release_until <= self.time {
            self.striking = false;
            return;
        }
        let Some(limb) = limbs.iter().find(|l| l.name == arms.bone) else { return };
        let along = |(x, y): Vec2, length: f32, angle: f32| (x - length * angle.sin(), y + length * angle.cos());
        let tip = along(limb.center, arms.hit_offset / UNIT * limb.scale - limb.size.1 / 2.0, limb.rotation);
        let rotation = limb.rotation + if limb.mirrored { -arms.bone_rotation } else { arms.bone_rotation };
        self.edge = Some(Edge { center: along(tip, 1.5, rotation), rotation });
        // Pas de coup à travers un mur.
        let wall = |s: &Solid| s.opaque() && s.kind != Kind::Hull && s.shape.crossed(tip, center);
        self.striking = self.striking && !solids.iter().any(wall);
    }

    /// Où frappe son arme à cet instant.
    pub fn point(&self) -> Option<Vec2> {
        self.edge.map(|e| e.center)
    }

    /// Zones balayées depuis le pas précédent, et la direction du mouvement.
    fn sweep(&self, arms: &Weapon) -> Option<(Vec<(Vec2, Polygon)>, Vec2)> {
        let (from, to) = (self.last_edge?, self.edge?);
        let (dx, dy) = (to.center.0 - from.center.0, to.center.1 - from.center.1);
        let length = dx.hypot(dy);
        if length < 1e-4 {
            return None;
        }
        let steps = (length / 0.5).ceil().clamp(1.0, 16.0);
        let zones = (1..=steps as i32).filter_map(|i| {
            let u = i as f32 / steps;
            let center = (from.center.0 + dx * u, from.center.1 + dy * u);
            Some((center, Polygon::rectangle(center, arms.hit_size, from.rotation + (to.rotation - from.rotation) * u)?))
        });
        Some((zones.collect(), (dx / length, dy / length)))
    }

    /// Vrai une fois par coup, quand l'arme heurte le décor (elle s'use alors un peu).
    pub fn hits_wall(&mut self, arms: &Weapon, solids: &[Solid]) -> bool {
        if !self.striking || self.wall_struck {
            return false;
        }
        let Some((zones, _)) = self.sweep(arms) else { return false };
        self.wall_struck = solids.iter().any(|s| s.kind == Kind::Plain && zones.iter().any(|(_, z)| z.overlaps(&s.shape)));
        if let Some((at, _)) = zones.last().filter(|_| self.wall_struck) {
            // ObjectHitEffect.
            let giant = self.timbre.kind == "GIANT" && self.timbre.scale > 1.5 && !arms.soft;
            noise::cue(if giant { "FX_GiantWeapon_WallBounce".to_string() } else { format!("Phys{}_WallBounce", arms.clash) }, *at);
            if arms.soft {
                noise::cue("Combat_Melee_HitSoft", *at);
            }
        }
        self.wall_struck
    }

    /// Zones et force du coup contre un mur cassable. Le jeu pousse à chaque pas de contact ;
    /// tout est compté en une fois, que `touches` doit confirmer.
    pub fn batter(&mut self, arms: &Weapon, touches: impl FnOnce(&[Polygon], f32) -> bool) {
        if !self.swinging || self.battered {
            return;
        }
        let Some((zones, _)) = self.sweep(arms) else { return };
        let zones: Vec<Polygon> = zones.into_iter().map(|(_, z)| z).collect();
        self.battered = touches(&zones, arms.damage * arms.push * 300.0 * 4.0);
    }

    /// Encaisse des dégâts ; vrai si le personnage en meurt.
    fn suffer(&mut self, damage: f32, interrupts: bool, traits: &Traits, player: bool, flinch: bool) -> bool {
        self.last_hit = self.time;
        self.next_health = self.time + RECHARGE_DELAY;
        if damage > 5.0 && interrupts && flinch && !(player && difficulty().easy()) {
            self.interrupt();
        }
        if self.armor > 1.0 {
            // L'armure encaisse tout ; seul le reste du coup qui la perce touche la santé.
            self.armor -= damage;
            if self.armor < 1.0 {
                self.health += self.armor - 1.0;
                self.armor = 0.0;
            }
        } else {
            self.health -= damage;
        }
        // EscapeDeath : le joueur à bout de forces a deux secondes de sursis.
        if player && difficulty() != Difficulty::Hard && self.health <= 1.0 && *self.escape.get_or_insert(self.time) > self.time - 2.0 {
            self.health = 1.0;
        }
        if flinch {
            self.recoil = (self.recoil + damage / traits.health.max(1.0) * 4.0).min(1.5);
        }
        let dies = self.health <= 0.0 && !traits.no_death;
        if flinch && !dies {
            self.moan();
        }
        dies
    }
}

/// Celui qui reçoit le coup.
pub struct Target<'t, 'a> {
    /// Identifiant stable le temps d'un coup.
    pub id: usize,
    pub fighter: &'t mut Fighter<'a>,
    pub guard: Option<&'t mut Guard>,
    pub traits: &'t Traits,
    pub limbs: &'t [Limb<'a>],
    /// Centre du corps, en unités du monde.
    pub center: Vec2,
    pub facing_left: bool,
    /// Est-ce le joueur ? (Sinon, c'est lui qui frappe.)
    pub player: bool,
}

pub struct Hit {
    pub outcome: Outcome,
    /// Force à appliquer au corps pendant ce pas.
    pub force: Vec2,
}

/// Os qui ont un corps physique chez un humain, et sa taille (BonePhyiscsFunc.SetupBone).
fn hit_box(limb: &Limb) -> Option<Polygon> {
    const SKIPPED: [&str; 8] = ["skirt", "toes", "hand", "shield", "weapon", "hips", "foot", "neck"];
    if SKIPPED.iter().any(|s| limb.name.contains(s)) {
        return None;
    }
    let (w, h) = limb.size;
    let size = if limb.name.contains("torso") {
        (w * 0.75, h * 0.75)
    } else if limb.name.contains("calf") {
        (w, h / 2.0)
    } else {
        (w / 2.0, h / 2.0)
    };
    Polygon::rectangle(limb.center, size, limb.rotation)
}

/// Le coup de `attacker` atteint-il `target` pendant ce pas ?
/// `speed` : vitesse du corps de l'attaquant, qui alourdit le coup.
pub fn strike(attacker: &mut Fighter, arms: &Weapon, center: Vec2, facing_left: bool, speed: f32, target: Target) -> Option<Hit> {
    if !attacker.striking || target.traits.untouchable {
        return None;
    }
    let (zones, way) = attacker.sweep(arms)?;
    let boxes: Vec<(&Limb, Polygon)> = target.limbs.iter().filter(|l| !target.traits.colossal || !["thigh", "calf", "forearm", "bicep"].iter().any(|n| l.name.contains(n))).filter_map(|l| Some((l, hit_box(l)?))).collect();
    let (point, limb) = zones.iter().find_map(|(at, zone)| {
        let distance = |l: &Limb| (l.center.0 - at.0).hypot(l.center.1 - at.1);
        let touched = boxes.iter().filter(|(_, b)| b.overlaps(zone)).map(|(l, _)| *l);
        touched.min_by(|a, b| distance(a).total_cmp(&distance(b))).map(|l| (*at, l))
    })?;
    let rush = speed.min(100.0) / 100.0;
    let push = arms.damage * arms.push * 300.0 * (1.0 + rush * 4.0) * attacker.might().1;
    let along = |f: f32| (way.0 * f, way.1 * f);
    if let Some(known) = attacker.struck.iter_mut().find(|s| s.target == target.id) {
        let force = push / 2.5;
        if known.pushed >= 50000.0 {
            return None;
        }
        known.pushed += force;
        return Some(Hit { outcome: Outcome::Pushed, force: along(force) });
    }
    if attacker.struck_alive > 1 {
        return None;
    }
    attacker.struck.push(Struck { target: target.id, pushed: push });
    let traits = target.traits;
    let most = MAX_PUSH * attacker.might().1;
    let clamp = |f: Vec2| (f.0.clamp(-most, most), f.1.clamp(-most, most));
    let force = clamp(along(push * 3.5));
    let victim = target.fighter;
    if !victim.alive() {
        return Some(Hit { outcome: Outcome::Pushed, force });
    }
    attacker.struck_alive += 1;
    let from_behind = facing_left == target.facing_left && (center.0 > target.center.0) == facing_left;
    let blow = Blow {
        damage: arms.damage * (1.0 + rush * 2.0) * attacker.might().0,
        point,
        head: limb.name == "head",
        way,
        behind: if from_behind { arms.unaware } else { 1.0 },
        shield_damage: arms.shield_damage,
        interrupts: !arms.no_interrupt,
        fire: arms.fire,
        pierces: false,
        godsbane: arms.godsbane,
        glint: 0.0,
        din: Din { clash: arms.clash.clone(), melee: true },
    };
    let outcome = land(Target { fighter: victim, ..target }, &blow);
    // GiantFightWeapon : un recul à la mesure des géants, moindre derrière un bouclier.
    let force = if traits.colossal {
        let most = most * if outcome == Outcome::Blocked { 20.0 } else { 60.0 };
        ((way.0 * push * 3.5).clamp(-most, most), 0.0)
    } else {
        force
    };
    if outcome == Outcome::Blocked && !traits.no_damage {
        // L'attaquant est repoussé par le bouclier.
        attacker.charge = 0.0;
        attacker.stunned_until = attacker.time + attacker.moves.duration("torso-blockstun") + 0.1;
        attacker.strike_until = 0.0;
        attacker.release_until = 0.0;
    }
    Some(Hit { outcome, force })
}

/// Ce que fait entendre ce qui frappe : HitSoundClass, et si c'est au corps à corps. Rien : un souffle, une chute.
#[derive(Clone, Default)]
pub struct Din {
    pub clash: String,
    pub melee: bool,
}

impl Din {
    /// Contre du dur : plus le coup est fort, plus ça sonne.
    fn bounce(&self, damage: f32, at: Vec2) {
        if !self.clash.is_empty() {
            let name = |end: &str| format!("Phys{}_WallBounce{end}", self.clash);
            noise::first(if damage > 20.0 { vec![name("_Hard"), name("_Soft"), name("")] } else { vec![name("_Soft"), name("")] }, at);
        }
    }

    /// Dans un corps.
    fn bite(&self, lethal: bool, skin: Skin, damage: f32, at: Vec2) {
        match skin {
            Skin::Flesh if self.clash.is_empty() => noise::cue("Combat_Melee_HitFlesh", at),
            Skin::Flesh => {
                let base = format!("Phys{}_Body{}", self.clash, if self.melee { "MeleeHit" } else { "ProjectileHit" });
                let mut names = vec![format!("{base}_NonLethal"), base.clone(), format!("Phys{}_BodyMeleeHit_NonLethal", self.clash)];
                if lethal {
                    names.insert(0, format!("{base}_Lethal"));
                }
                noise::first(names, at);
            }
            Skin::Wood => noise::cue("Physics_Projectile_Metal_Soft", at),
            Skin::Hard => self.bounce(damage, at),
            Skin::Leaves => {}
        }
    }
}

/// Un coup, une flèche ou un souffle qui arrive sur quelqu'un.
pub struct Blow {
    pub damage: f32,
    pub point: Vec2,
    pub head: bool,
    /// Direction du choc.
    pub way: Vec2,
    /// Multiplie les dégâts reçus dans le dos.
    pub behind: f32,
    pub shield_damage: f32,
    pub interrupts: bool,
    pub fire: bool,
    /// NoArmor, sans bouclier : rien ne l'arrête.
    pub pierces: bool,
    pub godsbane: bool,
    /// C'est un trait : ce qu'il coûte au miroir qui le renvoie.
    pub glint: f32,
    pub din: Din,
}

/// DamageHit : bouclier, tête, difficulté, puis santé et mort.
pub fn land(mut target: Target, blow: &Blow) -> Outcome {
    let victim = target.fighter;
    let flinch = victim.next_flinch < victim.time;
    if flinch {
        victim.next_flinch = victim.time + 0.5;
    }
    // Entre les deux géants, la difficulté ne compte pas.
    let mut damage = blow.damage * if target.traits.colossal { 1.0 } else if target.player { difficulty().taken() } else { difficulty().dealt() };
    if !target.player {
        victim.shown = 2.0;
    }
    if let Some(guard) = target.guard.as_deref_mut().filter(|g| g.mirror && blow.glint > 0.0 && g.strength > 0.0 && victim.shield_up && covered(g.cover, target.center, target.facing_left, blow.point)) {
        guard.strength = (guard.strength - blow.glint).max(0.0);
        noise::cue(guard.cover.ring(), blow.point);
        return Outcome::Mirrored;
    }
    victim.pricked |= blow.godsbane;
    if victim.under(Potion::Ward) || (victim.warded && !blow.godsbane) || (target.traits.head_only && !blow.head) {
        return Outcome::Blocked;
    }
    if let Some(guard) = target.guard.filter(|g| !blow.pierces && victim.shield_up && covered(g.cover, target.center, target.facing_left, blow.point)) {
        guard.strength = (guard.strength - damage * blow.shield_damage / 2.0).max(0.0);
        if flinch {
            noise::cue(guard.cover.ring(), blow.point);
            blow.din.bounce(damage, blow.point);
        }
        if guard.strength <= 0.0 {
            noise::cue("FX_ShieldBreak", blow.point);
        }
        return Outcome::Blocked;
    }
    if target.traits.no_damage {
        return Outcome::Blocked;
    }
    if blow.head && flinch && !target.traits.no_head_bonus {
        damage *= 2.0;
    }
    if !target.player && flinch {
        damage *= blow.behind;
    }
    if blow.fire && damage > 0.0 && !target.traits.fireproof {
        victim.burn_until = victim.time + BURN_TIME;
    }
    victim.at = target.center;
    if flinch && damage > 0.0 {
        blow.din.bite(damage > victim.health, victim.timbre.skin, damage, blow.point);
        if blow.behind > 1.0 && !target.player && !victim.timbre.quiet {
            noise::cue("FX_Backtab_Accent", victim.at);
        }
    }
    let armor = if blow.pierces { std::mem::take(&mut victim.armor) } else { 0.0 };
    let dies = victim.suffer(damage, blow.interrupts, target.traits, target.player, flinch);
    victim.armor += armor;
    if !dies {
        if target.player && damage > 13.0 {
            noise::cue("UI_CombatDrum_PlayerDamage_01", target.center);
        }
        return Outcome::Hurt;
    }
    if target.player {
        noise::cue("UI_CombatDrum_PlayerDie_01", target.center);
    }
    // Poussé dans son dos, il tombe en avant.
    victim.die(blow.way.0 < 0.0, target.facing_left);
    Outcome::Killed
}

/// Premier os que traverse le trait de `from` à `to` : fraction du trajet et os.
pub fn pierced<'l, 'a>(limbs: &'l [Limb<'a>], from: Vec2, to: Vec2) -> Option<(f32, &'l Limb<'a>)> {
    let hits = limbs.iter().filter_map(|l| Some((hit_box(l)?.entry(from, to)?.0, l)));
    hits.min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Os que recouvre une zone, le plus proche de son centre : son milieu, et si c'est la tête.
pub fn grazed(limbs: &[Limb], zone: &Polygon, from: Vec2) -> Option<(Vec2, bool)> {
    let distance = |l: &Limb| (l.center.0 - from.0).hypot(l.center.1 - from.1);
    let touched = limbs.iter().filter(|l| hit_box(l).is_some_and(|b| b.overlaps(zone)));
    touched.min_by(|a, b| distance(a).total_cmp(&distance(b))).map(|l| (l.center, l.name == "head"))
}

/// Un corps centré en `center` marche-t-il sur ce qui est posé en `at` ?
pub fn treads(center: Vec2, size: Vec2, at: Vec2, half: f32) -> bool {
    let feet = center.1 + size.1 / 2.0;
    (center.0 - at.0).abs() < half + size.0 * 0.2 && feet > at.1 - 1.0 && feet < at.1 + 1.5
}

/// Souffle d'une explosion en `at` sur un corps (`direct` : celui que le projectile a touché) : dégâts et poussée, None s'il est à l'abri.
pub fn blown(blast: Explosion, at: Vec2, center: Vec2, solids: &[Solid], direct: bool) -> Option<(Blow, Vec2)> {
    let (dx, dy) = (center.0 - at.0, center.1 - at.1);
    let distance = dx.hypot(dy);
    let from = (at.0, at.1 - 0.5);
    if distance > blast.size || solids.iter().any(|s| s.opaque() && s.shape.entry(from, center).is_some_and(|(t, _)| t > 0.0)) {
        return None;
    }
    let way = (dx / distance.max(0.1), dy / distance.max(0.1));
    // À bout portant, le jeu n'a pas de plafond ; on s'arrête à trois unités.
    let damage = if direct { blast.damage } else { blast.size / distance.max(3.0) * blast.damage / 2.0 };
    let blow = Blow { damage, point: center, head: false, way, behind: 1.0, shield_damage: 1.0, interrupts: true, fire: blast.fire, pierces: false, godsbane: blast.godsbane, glint: 0.0, din: Din::default() };
    // ExplodeForce : 15 pour une jarre.
    // Farseer : la poussée décroît jusqu'au bord du souffle.
    let push = MAX_PUSH * (blast.force / 15.0).min(1.0) * (1.0 - distance / blast.size).max(0.0);
    Some((blow, (way.0 * push, (way.1 - 0.5) * push)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{Bone, Keyframe};

    const NAMES: [&str; 7] = [
        "base-stand", "torso-meleethrust-charge", "torso-meleethrust-release", "torso-shield-block", "torso-blockstun", "death-quick01", "death-quick02",
    ];

    fn animations() -> Vec<Animation> {
        let bone = Bone { name: "torso".into(), hidden: false, parent: -1, texture: 0, x: 0.0, y: 0.0, rotation: 0.0, flip_h: false, flip_v: false };
        let key = |frame| Keyframe { frame, trigger: String::new(), flip_v: false, flip_h: false, bones: vec![Bone { name: bone.name.clone(), ..bone }] };
        NAMES.iter().map(|_| Animation { frame_rate: 10, loop_frame: -1, textures: vec![], keyframes: vec![key(0), key(3)] }).collect()
    }

    fn limb(name: &str, x: f32, y: f32) -> Limb<'_> {
        Limb { name, center: (x, y), rotation: 0.0, size: (2.0, 4.0), scale: 1.0, mirrored: false }
    }

    /// Un attaquant en (0, 0), tourné à droite, dont l'arme balaie jusqu'en (5, 0).
    fn swinging<'a>(moves: Moves<'a>) -> Fighter<'a> {
        let mut f = Fighter::new(moves, &Traits::default());
        f.striking = true;
        f.last_edge = Some(Edge { center: (2.0, 0.0), rotation: 0.0 });
        f.edge = Some(Edge { center: (5.0, 0.0), rotation: 0.0 });
        f
    }

    fn hit(attacker: &mut Fighter, victim: &mut Fighter, guard: Option<&mut Guard>, limbs: &[Limb], player: bool) -> Option<Hit> {
        // `limbs` et `victim` n'ont pas la même durée de vie : on recopie les os du test.
        let limbs: Vec<Limb> = limbs.iter().map(|l| Limb { name: if l.name == "head" { "head" } else { "torso" }, ..*l }).collect();
        let traits = Traits { health: 100.0, ..Traits::default() };
        let arms = Weapon { damage: 20.0, hands: false, no_interrupt: false, ..Weapon::default() };
        strike(attacker, &arms, (0.0, 0.0), false, 0.0, Target { id: 1, fighter: victim, guard, traits: &traits, limbs: &limbs, center: (5.0, 0.0), facing_left: true, player })
    }

    #[test]
    fn la_difficulte_regle_les_coups() {
        let anims = animations();
        let moves = Moves { anims: &anims, names: &NAMES };
        let traits = Traits { health: 100.0, ..Traits::default() };
        // Ce qui reste au joueur après un coup de 20 alors qu'il armait le sien, et s'il l'arme encore.
        let after = |to: Difficulty, damage: f32| {
            set_difficulty(to);
            let mut v = Fighter::new(moves, &traits);
            (v.time, v.charge) = (1.0, 0.5);
            let dies = v.suffer(damage * difficulty().taken(), true, &traits, true, true);
            (v.health, v.charge > 0.0, dies)
        };
        assert_eq!(after(Difficulty::Easy, 20.0), (100.0 - 20.0 * 0.33, true, false));
        assert_eq!(after(Difficulty::Medium, 20.0), (100.0 - 20.0 * 0.495, false, false));
        // Le dernier souffle ne sauve pas l'Olympien.
        assert!(!after(Difficulty::Medium, 500.0).2 && after(Difficulty::Hard, 500.0).2);
        set_difficulty(Difficulty::Medium);
    }

    #[test]
    fn les_geants_se_frappent_sans_la_difficulte() {
        let anims = animations();
        let moves = Moves { anims: &anims, names: &NAMES };
        let traits = Traits { health: 350.0, colossal: true, ..Traits::default() };
        let arms = Weapon { damage: 35.0, push: 20.0, hands: false, ..Weapon::default() };
        let blow = |name: &'static str, player| {
            let (mut a, mut v) = (swinging(moves), Fighter::new(moves, &traits));
            v.time = 1.0;
            let limbs = [limb(name, 5.0, 0.0)];
            let hit = strike(&mut a, &arms, (0.0, 0.0), false, 0.0, Target { id: 1, fighter: &mut v, guard: None, traits: &traits, limbs: &limbs, center: (5.0, 0.0), facing_left: true, player });
            (hit.map(|h| h.force), v.health)
        };
        let (force, health) = blow("torso", true);
        assert_eq!((health, blow("torso", false).1), (315.0, 315.0));
        assert!(force.is_some_and(|f| f.0 > MAX_PUSH && f.1 == 0.0));
        // Ses bras et ses jambes n'ont pas de corps.
        assert_eq!(blow("thigh", true), (None, 350.0));
    }

    #[test]
    fn un_coup_ne_compte_qu_une_fois() {
        let anims = animations();
        let moves = Moves { anims: &anims, names: &NAMES };
        let (mut a, mut v) = (swinging(moves), Fighter::new(moves, &Traits { health: 100.0, ..Traits::default() }));
        v.time = 1.0;
        let first = hit(&mut a, &mut v, None, &[limb("torso", 5.0, 0.0)], false).unwrap();
        assert_eq!((first.outcome, v.health), (Outcome::Hurt, 100.0 - 20.0 * difficulty().dealt()));
        assert!(first.force.0 > 0.0 && first.force.0 <= MAX_PUSH);
        let second = hit(&mut a, &mut v, None, &[limb("torso", 5.0, 0.0)], false).unwrap();
        assert_eq!((second.outcome, v.health), (Outcome::Pushed, 100.0 - 20.0 * difficulty().dealt()));
    }

    #[test]
    fn tete_et_hors_de_portee() {
        let anims = animations();
        let moves = Moves { anims: &anims, names: &NAMES };
        let (mut a, mut v) = (swinging(moves), Fighter::new(moves, &Traits { health: 100.0, ..Traits::default() }));
        v.time = 1.0;
        assert!(hit(&mut a, &mut v, None, &[limb("torso", 9.0, 0.0)], false).is_none());
        hit(&mut a, &mut v, None, &[limb("head", 5.0, 0.0)], false).unwrap();
        assert!((v.health - (100.0 - 40.0 * difficulty().dealt())).abs() < 1e-3);
    }

    #[test]
    fn bouclier_use_et_etourdit() {
        let anims = animations();
        let moves = Moves { anims: &anims, names: &NAMES };
        let (mut a, mut v) = (swinging(moves), Fighter::new(moves, &Traits { health: 100.0, ..Traits::default() }));
        (v.time, v.shield_up) = (1.0, true);
        let mut guard = Guard { cover: Cover::Medium, strength: 45.0, full: 45.0, mirror: false };
        let result = hit(&mut a, &mut v, Some(&mut guard), &[limb("torso", 5.0, 0.0)], true).unwrap();
        assert_eq!((result.outcome, v.health), (Outcome::Blocked, 100.0));
        assert!((guard.strength - (45.0 - 20.0 * difficulty().taken() / 2.0)).abs() < 1e-4);
        assert!(a.stunned_until > a.time && a.strike_until <= a.time);
    }

    #[test]
    fn protections_des_dieux_et_des_geants() {
        let anims = animations();
        let moves = Moves { anims: &anims, names: &NAMES };
        let blow = |head, godsbane| Blow { damage: 5.0, point: (1.0, 0.0), head, way: (1.0, 0.0), behind: 1.0, shield_damage: 1.0, interrupts: false, fire: false, pierces: false, godsbane, glint: 0.0, din: Din::default() };
        let hit = |fighter: &mut Fighter, traits: &Traits, blow: Blow| {
            fighter.time += 1.0;
            land(Target { id: 1, fighter, guard: None, traits, limbs: &[], center: (0.0, 0.0), facing_left: false, player: false }, &blow)
        };
        // HeadHitOnly : Brontès ne craint que les coups à la tête.
        let giant = Traits { health: 800.0, head_only: true, ..Traits::default() };
        let mut v = Fighter::new(moves, &giant);
        assert!(hit(&mut v, &giant, blow(false, false)) == Outcome::Blocked && hit(&mut v, &giant, blow(true, false)) == Outcome::Hurt);
        // Seule la lance de Diomède entame Arès, et cela se sait.
        let god = Traits { health: 800.0, ..Traits::default() };
        let mut v = Fighter::new(moves, &god);
        v.warded = true;
        assert!(hit(&mut v, &god, blow(true, false)) == Outcome::Blocked && !v.pricked);
        assert!(hit(&mut v, &god, blow(false, true)) == Outcome::Hurt && v.pricked);
    }

    #[test]
    fn cone_du_bouclier() {
        assert!(covered(Cover::Small, (0.0, 0.0), false, (3.0, 0.5)));
        assert!(!covered(Cover::Small, (0.0, 0.0), false, (3.0, 3.0)));
        assert!(covered(Cover::Large, (0.0, 0.0), false, (1.0, 3.0)));
        assert!(!covered(Cover::Large, (0.0, 0.0), true, (3.0, 0.0)));
    }

    #[test]
    fn sursis_puis_mort() {
        let anims = animations();
        let moves = Moves { anims: &anims, names: &NAMES };
        let traits = Traits { health: 10.0, ..Traits::default() };
        let mut v = Fighter::new(moves, &traits);
        v.time = 10.0;
        assert!(!v.suffer(30.0, true, &traits, true, true) && v.health == 1.0);
        v.time = 13.0;
        assert!(v.suffer(30.0, true, &traits, true, true));
        // Les adversaires n'ont pas ce sursis.
        assert!(Fighter::new(moves, &traits).suffer(30.0, true, &traits, false, true));
    }

    #[test]
    fn brulure() {
        let anims = animations();
        let moves = Moves { anims: &anims, names: &NAMES };
        let traits = Traits { health: 12.0, ..Traits::default() };
        let burnt = |player: bool| {
            let mut v = Fighter::new(moves, &traits);
            v.burn_until = BURN_TIME;
            for _ in 0..240 {
                v.time += STEP;
                v.burn(&traits, false, player);
            }
            (v.health, v.alive())
        };
        // Trois fois cinq points : mortel pour un adversaire, jamais pour le joueur.
        assert_eq!(burnt(false), (0.0, false));
        let (health, alive) = burnt(true);
        assert!(alive && (health - (12.0 - 3.0 * 5.0 * difficulty().taken())).abs() < 1e-3, "{health}");
    }

    #[test]
    fn marcher_sur_un_piege() {
        // Corps de 7 unités de haut, piège à ses pieds.
        let on = |x: f32, y: f32| treads((0.0, 0.0), (3.0, 7.0), (x, y), 1.5);
        assert!(on(1.0, 3.0) && !on(4.0, 3.0) && !on(1.0, 8.0) && !on(1.0, 0.0));
    }

    #[test]
    fn charge_puis_frappe() {
        let anims = animations();
        let moves = Moves { anims: &anims, names: &NAMES };
        let mut main = Player::new(&anims, 0);
        let mut f = Fighter::new(moves, &Traits::default());
        let arms = Weapon { charge: 1.0, ..Weapon::default() };
        let mut struck_at = None;
        for i in 0..60 {
            f.act(Wants { attack: i == 0, ..Wants::default() }, &arms, "", false, &main);
            f.advance(&mut main, 1.0, &arms);
            if f.striking && struck_at.is_none() {
                struck_at = Some(i as f32 * STEP);
            }
        }
        // 0,1 s de transition puis 0,3 s de charge, sans retenir la touche.
        let at = struck_at.expect("aucun coup");
        assert!((0.38..0.46).contains(&at), "{at}");
        assert!((f.stamina - 0.9).abs() < 1e-4 && !f.busy());
    }
}
