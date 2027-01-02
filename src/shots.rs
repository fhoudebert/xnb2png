//! Flèches, armes lancées, bombes et pièges (CreateProjectile de CWeaponsFunc.cs, CharacterObjectDamage
//! et CauseExplosion d'OFunc.cs). Un projectile est un segment qui vole la pointe en avant.
use crate::actors::{self, Fixed};
use crate::combat::{Blow, Din, Outcome};
use crate::crowd::Crowd;
use crate::equipment::Gear;
use crate::game::Play;
use crate::inventory::{Lesson, Ware};
use crate::memory::Left;
use crate::level::{Level, UNIT};
use crate::noise::{self, Bank, Noise};
use crate::objects::Class;
use crate::physics::{Kind, Polygon, Solid, Vec2, GRAVITY, STEP};

/// Durée pendant laquelle un trait brisé reste visible.
const BROKEN_TIME: f32 = 3.0;
/// Temps que des mâchoires restent sur une jambe.
pub const SNARE_TIME: f32 = 1.0;
/// RemoveInHand des bombes, à défaut d'autre mèche.
const FUSE: f32 = 2.0;

/// Champs de GameObjectClass utiles au vol.
#[derive(Clone, Debug)]
pub struct Ammo {
    pub classfile: String,
    /// DisqusReturn : il revient dans la main de celui qui l'a lancé.
    returns: bool,
    /// Vitesse de départ, en unités par seconde.
    pub speed: f32,
    damage: f32,
    slow: f32,
    fast: f32,
    /// Au-delà de cette vitesse, il se plante.
    stick: f32,
    bounce: f32,
    spins: bool,
    damping: f32,
    /// IgnoreGravity : il file tout droit.
    floats: bool,
    /// ForceThrow : attaquer, c'est le lancer. KeepOnThrow : il reste en main.
    pub forced: bool,
    pub keeps: bool,
    /// IgnorePotions : il perce la protection des dieux.
    godsbane: bool,
    length: f32,
    /// Ce que le choc ajoute à TotalForce, par unité de vitesse.
    punch: f32,
    pub shield_damage: f32,
    fire: bool,
    /// Solidité perdue au choc : 1. Zéro : il ne resservira pas.
    vanishes: bool,
    pub number: usize,
    explosion: Option<Explosion>,
    on_impact: bool,
    /// CharactersSpawnOnRemove : qui paraît où il disparaît.
    pub spawns: Option<String>,
    /// RemoveAfterHitTime d'un trait explosif : il saute ce temps après s'être planté.
    after_hit: Option<f32>,
    pub trap: Option<Trap>,
    /// Image repliée : en main, refermé sur une jambe ou désamorcé.
    pub closed: Option<Gear>,
    /// Épaisseur, en unités : un piège posé reste à plat.
    height: f32,
    /// Effets de particules : explosion, morsure, et flamme tant qu'il est allumé.
    burst: String,
    bite: Option<String>,
    pub flame: Option<String>,
    /// OnInHand : il brûle déjà dans la main.
    pub lit_in_hand: bool,
    /// Rocher ou jarre : il se brise au premier choc, avec cet effet.
    shatters: Option<String>,
    /// HitSoundClass, et le repli de ProjectileHit quand la banque n'a rien pour elle.
    clash: String,
    thud: &'static str,
    /// SoundClass : il siffle en vol.
    hum: String,
    /// ExplosionSound, ou ExplosionSoundDirectHit.
    pub bang: Option<String>,
    /// AmbientSound : la mèche qui brûle.
    hiss: Option<String>,
}

/// Ce qui attend qu'on marche dessus.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Trap {
    /// CharacterStickOnTouch : mord au contact, et force à marcher.
    Jaws,
    /// RemoveOnCharacterHitDistance : saute `delay` secondes après qu'on s'est approché à `near`.
    Mine { near: f32, delay: f32 },
    /// CharactersSpawnOnRemove : une fois au sol, une sentinelle prend sa place.
    Kit,
}

impl Trap {
    pub fn read(class: &Class) -> Option<Trap> {
        if class.flag("CharacterStickOnTouch") {
            return Some(Trap::Jaws);
        }
        if class.text("CharactersSpawnOnRemove.string").is_some_and(|c| c.contains("sentry")) {
            return Some(Trap::Kit);
        }
        let near = class.number("RemoveOnCharacterHitDistance").filter(|d| *d > 0.0)?;
        Some(Trap::Mine { near, delay: class.number("RemoveOnCharacterHit").unwrap_or(0.0) })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Explosion {
    pub size: f32,
    pub damage: f32,
    /// ExplodeForce.
    pub force: f32,
    /// FireHit : il enflamme.
    pub fire: bool,
    /// ExplosionIgnoreTeam : il épargne celui qui l'a lancé.
    spares: bool,
    /// ExplodeBoatsOnly : il ne secoue que les bateaux.
    pub boats: bool,
    /// IgnorePotions = FULLSHIELD.
    pub godsbane: bool,
    fuse: f32,
}

impl Explosion {
    pub fn read(class: &Class) -> Option<Explosion> {
        let size = class.number("ExplodeSize").filter(|s| *s > 0.0)?;
        Some(Explosion { size, damage: class.number("ExplodeDamage").unwrap_or(0.0), force: class.number("ExplodeForce").unwrap_or(15.0), fire: class.flag("FireHit"), spares: class.flag("ExplosionIgnoreTeam"), boats: class.flag("ExplodeBoatsOnly"), godsbane: bane(class), fuse: f32::MAX })
    }
}

/// IgnorePotions : la protection des dieux ne l'arrête pas.
fn bane(class: &Class) -> bool {
    class.text("IgnorePotions").is_some_and(|p| p.contains("FULLSHIELD"))
}

impl Ammo {
    pub fn read(class: &Class, classfile: &str) -> Self {
        let n = |name, default: f32| class.number(name).unwrap_or(default);
        let (w, h) = (n("Width", 1.0), n("Height", 1.0));
        let mass = (w * h * n("Density", 0.45)).max(0.01);
        // ApplyForce agit pendant un pas.
        let speed = class.number("ProjLaunchVelocity").filter(|v| *v > 0.0).unwrap_or(n("ProjLaunchForce", 0.0) * STEP / mass);
        let size = n("ExplodeSize", 0.0);
        let trap = Trap::read(class);
        // Le feu grégeois disparaît, donc explose, au premier choc (RemoveAfterHitTime).
        let brittle = class.flag("ExplodeOnRemove") && class.number("RemoveInHand").is_none() && class.number("RemoveAfterHitTime").is_some_and(|t| t > 0.0 && t < 0.1);
        let on_impact = class.flag("ExplodeOnCollision") || class.flag("ExplodeOnBreak") || brittle;
        let explodes = size > 0.0 && (on_impact || class.flag("ExplodeOnRemove"));
        let after_hit = class.number("RemoveAfterHitTime").filter(|t| *t >= 0.1 && explodes && !on_impact && trap.is_none() && class.number("RemoveInHand").is_none());
        let fuse = if trap.is_some() || after_hit.is_some() { f32::MAX } else { n("RemoveInHand", FUSE) };
        let effect = |name: &str| class.text(name).map(str::to_string);
        Ammo {
            classfile: classfile.to_string(),
            speed,
            damage: n("MaxDamage", 0.0),
            slow: n("ProjMinDamageVelocity", 0.0),
            fast: n("ProjMaxDamageVelocity", 0.0),
            stick: n("ProjStickVelocity", 0.0),
            bounce: n("Restitution", 0.3),
            spins: class.flag("ProjAllowSpin") || class.kind() == "CARRY_ITEM",
            damping: n("LinearDamping", 1.0),
            floats: class.flag("IgnoreGravity") || class.flag("IgnoreGravityProjectile"),
            forced: class.flag("ForceThrow"),
            keeps: class.flag("KeepOnThrow"),
            godsbane: bane(class),
            length: h,
            punch: mass * 200.0 * n("PushMultiply", 1.0),
            shield_damage: n("ShieldDamageMultiply", 1.0),
            fire: class.flag("FireHit"),
            vanishes: class.number("RemoveAfterHitTime").is_some_and(|t| t > 0.0 && t < 1.0),
            number: n("ProjectileNumber", 1.0) as usize,
            explosion: explodes.then(|| Explosion { size, damage: n("ExplodeDamage", 0.0), force: n("ExplodeForce", 15.0), fire: class.flag("FireHit"), spares: class.flag("ExplosionIgnoreTeam"), boats: false, godsbane: bane(class), fuse }),
            on_impact,
            after_hit,
            spawns: class.text("CharactersSpawnOnRemove.string").map(|c| c.trim().replace('\\', "/")),
            trap,
            returns: class.flag("DisqusReturn"),
            closed: None,
            height: h,
            burst: effect("ExplosionParticleEffect").unwrap_or_else(|| "explosion-small".to_string()),
            bite: effect("ThrowHitParticleEffect"),
            flame: effect("ParticleEffect"),
            lit_in_hand: class.flag("OnInHand"),
            clash: class.text("HitSoundClass").unwrap_or("").to_string(),
            thud: match class.text("ProjectileHit") {
                Some("BOW") => "Physics_Projectile_Wood_Soft",
                Some("SOFT") => "Physics_Projectile_Generic_Soft",
                _ => "Physics_Projectile_Metal_Soft",
            },
            hum: class.text("SoundClass").unwrap_or("").to_string(),
            bang: class.text("ExplosionSoundDirectHit").or_else(|| class.text("ExplosionSound")).filter(|s| !s.is_empty()).map(str::to_string),
            hiss: class.text("AmbientSound").filter(|s| !s.is_empty()).map(str::to_string),
            shatters: (class.kind() == "CARRY_ITEM").then(|| effect("BreakParticleEffect").unwrap_or_else(|| "impact-stomp-small".to_string())),
        }
    }

    pub fn train(&mut self, lesson: &Lesson) {
        self.damage *= 1.0 + lesson.damage;
    }

    /// Il roule et rebondit comme une bombe.
    fn rolls(&self) -> bool {
        self.explosion.is_some() && self.after_hit.is_none()
    }

    /// CharacterObjectDamage : rien sous la vitesse minimale, le double à pleine vitesse.
    fn harm(&self, speed: f32) -> f32 {
        if speed < self.slow {
            0.0
        } else if self.slow > 0.0 {
            self.damage * (1.0 + (speed.min(self.fast) - self.slow) / (self.fast - self.slow).max(1.0))
        } else {
            self.damage
        }
    }

    /// Le choc d'un trait allant de `from` à `to`, à la fraction `t` du trajet.
    pub fn blow(&self, damage: f32, from: Vec2, to: Vec2, t: f32, head: bool) -> Blow {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = dx.hypot(dy).max(1e-3);
        let point = (from.0 + dx * t, from.1 + dy * t);
        Blow { damage, point, head, way: (dx / length, dy / length), behind: 1.0, shield_damage: self.shield_damage, interrupts: true, fire: self.fire, pierces: false, godsbane: self.godsbane, glint: if self.classfile.contains("Zeus-bolt") { 1e6 } else { 1.0 }, din: Din { clash: self.clash.clone(), melee: false } }
    }

    /// Points du trajet à venir, tous les deux pas, pour montrer la visée.
    pub fn path(&self, from: Vec2, velocity: Vec2, solids: &[Solid]) -> Vec<Vec2> {
        let (mut at, mut v) = (from, velocity);
        let mut points = Vec::new();
        for i in 0..60 {
            v.1 += if self.floats { 0.0 } else { GRAVITY * STEP };
            let slow = 1.0 - self.damping * STEP;
            v = (v.0 * slow, v.1 * slow);
            let next = (at.0 + v.0 * STEP, at.1 + v.1 * STEP);
            if obstacle(solids, at, next).is_some() {
                break;
            }
            at = next;
            if i % 2 == 1 {
                points.push(at);
            }
        }
        points
    }

    /// Angle de tir (positif vers le haut) qui atteint `to`, portée et chute comprises.
    pub fn aim(&self, from: Vec2, to: Vec2) -> f32 {
        let (dx, dy) = ((to.0 - from.0).abs().max(0.1), from.1 - to.1);
        let time = dx.hypot(dy) / self.speed.max(1.0);
        (dy + if self.floats { 0.0 } else { 0.5 * GRAVITY * time * time }).atan2(dx)
    }
}

/// Qui a tiré : le joueur ne se blesse pas, ses adversaires non plus entre eux.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Owner {
    Player,
    Foe(usize),
    /// Piège du niveau : il prend n'importe qui.
    Level,
}

/// Demande de tir, émise par un personnage au moment où il lâche le coup.
pub struct Launch {
    pub owner: Owner,
    pub ammo: Ammo,
    pub image: Gear,
    pub color: [f32; 4],
    pub from: Vec2,
    /// Point du corps d'où vérifier qu'aucun mur ne sépare l'arme du tireur.
    pub center: Vec2,
    pub velocity: Vec2,
    /// Objet et solidité, pour pouvoir le ramasser ensuite.
    pub ware: Option<(Ware, f32)>,
}

enum State {
    Flying,
    /// Planté dans le décor, ou posé au sol.
    Resting,
    /// Planté dans un personnage : son rang, et l'écart à son centre.
    Carried(usize, Vec2),
    /// Il revient vers le joueur, à travers tout.
    Homing,
}

struct Shot {
    /// Pour retrouver ce qu'on entend de lui.
    serial: u32,
    launch: Launch,
    position: Vec2,
    velocity: Vec2,
    rotation: f32,
    state: State,
    age: f32,
    /// Âge auquel il disparaît (ou explose).
    until: f32,
    /// Piège tendu, et l'entité du niveau dont il vient.
    armed: bool,
    id: Option<i32>,
    /// Celui qu'il a touché en explosant ; usize::MAX : le joueur.
    hit: Option<usize>,
    /// Temps que met la trappe à s'ouvrir sous lui.
    wait: f32,
}

/// Effet de particules à montrer : son nom, où, et depuis quand s'il dure.
pub struct Cue {
    pub effect: String,
    pub at: Vec2,
    pub age: Option<f32>,
}

/// Vitesse d'une arme qui revient, et l'âge où elle fait demi-tour en vol. Le jeu applique une force : ici, l'allure est constante.
const HOMING: f32 = 75.0;
const RECALL: f32 = 1.5;

#[derive(Default)]
pub struct Shots {
    list: Vec<Shot>,
    /// Effets demandés pendant le dernier pas.
    pub cues: Vec<Cue>,
    /// Où poser une sentinelle du joueur.
    pub kits: Vec<(String, Vec2)>,
    /// Ce qui revient dans la main du joueur, et son usure.
    pub back: Vec<(Ware, f32)>,
    /// Ce qui vient de se briser : classe et lieu.
    pub smashed: Vec<(String, Vec2)>,
}

impl Ammo {
    /// Il se plante dans le décor.
    fn sticks(&self, at: Vec2) {
        noise::first(vec![format!("Phys{}_WallStick", self.clash), format!("Phys{}_WallProjectileStick", self.clash), self.thud.to_string()], at);
    }

    /// Il rebondit.
    fn bounces(&self, normal: Vec2, speed: f32, at: Vec2) {
        let name = |end: &str| format!("Phys{}_{end}", self.clash);
        let mut names = vec![name("WallBounce_Soft"), name("WallBounce"), if speed > 20.0 { "Debris_Medium" } else { "Debris_Light" }.to_string()];
        if speed > 20.0 {
            names.insert(0, name("WallBounce_Hard"));
        }
        if normal.1 < -0.75 {
            names.insert(0, name("GroundHit"));
        }
        noise::first(names, at);
    }
}

/// Premier solide rencontré de `a` à `b` : point (0 à 1) et normale.
fn obstacle(solids: &[Solid], a: Vec2, b: Vec2) -> Option<(usize, f32, Vec2)> {
    let hits = solids.iter().enumerate().filter(|(_, s)| s.opaque());
    hits.filter_map(|(i, s)| s.shape.entry(a, b).filter(|(_, n)| *n != (0.0, 0.0)).map(|(t, n)| (i, t, n))).min_by(|x, y| x.1.total_cmp(&y.1))
}

impl Shots {
    fn add(&mut self, mut launch: Launch, solids: &[Solid]) {
        // L'arme dépasse d'un mur : le trait part du corps.
        if obstacle(solids, launch.center, launch.from).is_some() {
            launch.from = launch.center;
        }
        let until = launch.ammo.explosion.filter(|_| !launch.ammo.on_impact).map_or(f32::MAX, |e| e.fuse);
        let (x, y) = launch.velocity;
        let armed = launch.ammo.trap.is_some();
        // Un piège se pose à plat.
        let rotation = if armed { 0.0 } else { y.atan2(x) + std::f32::consts::FRAC_PI_2 };
        self.list.push(Shot { position: launch.from, velocity: (x, y), rotation, state: State::Flying, age: 0.0, until, armed, id: None, hit: None, serial: noise::throat(), wait: 0.0, launch });
    }

    /// Un piège déjà tendu : du niveau (`id`), ou laissé par le joueur.
    pub fn set(&mut self, launch: Launch, rotation: f32, id: Option<i32>) {
        self.list.push(Shot { position: launch.from, velocity: (0.0, 0.0), rotation, state: State::Flying, age: 0.0, until: f32::MAX, armed: true, id, hit: None, serial: noise::throat(), wait: 0.0, launch });
    }

    /// Brise en vol ce qui passe à moins de `range` de `at` ; vrai s'il y avait de quoi.
    pub fn burst(&mut self, class: &str, at: Vec2, range: f32) -> bool {
        let near = |p: Vec2| (p.0 - at.0).hypot(p.1 - at.1) < range;
        let flying = self.list.iter_mut().filter(|s| matches!(s.state, State::Flying) && s.launch.ammo.classfile.contains(class) && near(s.position));
        let mut any = self.smashed.iter().any(|(c, p)| c.contains(class) && near(*p));
        for shot in flying {
            shot.until = 0.0;
            any = true;
        }
        any
    }

    /// Tout se décale d'autant : le joueur vient de faire un tour complet du décor.
    pub fn shift(&mut self, x: f32) {
        self.list.iter_mut().for_each(|s| s.position.0 += x);
    }

    /// Ceux de cette classe qui volent ou gisent encore.
    pub fn about(&self, class: &str) -> usize {
        self.list.iter().filter(|s| s.launch.ammo.classfile.contains(class)).count()
    }

    /// Quelque chose tombe de haut. Une mine saute au contact.
    pub fn fall(&mut self, mut launch: Launch) {
        if matches!(launch.ammo.trap, Some(Trap::Mine { .. })) {
            (launch.ammo.trap, launch.ammo.on_impact) = (None, true);
        }
        self.list.push(Shot { position: launch.from, velocity: (0.0, 1.0), rotation: 0.0, state: State::Flying, age: 0.0, until: f32::MAX, armed: false, id: None, hit: None, serial: noise::throat(), wait: 0.7, launch });
    }

    /// Une arme qui touche des mâchoires les referme (WeaponHitBody) ; vrai si c'est le cas.
    pub fn disarm(&mut self, zones: &[Polygon], level: &mut Level) -> bool {
        let mut any = false;
        for s in self.list.iter_mut().filter(|s| s.armed && s.launch.ammo.trap == Some(Trap::Jaws) && matches!(s.state, State::Resting)) {
            let (w, h) = (s.launch.image.size.0 / UNIT, s.launch.ammo.height);
            let body = Polygon::rectangle(s.position, (w, h), s.rotation);
            if body.is_some_and(|b| zones.iter().any(|z| z.overlaps(&b))) {
                s.shut(level);
                any = true;
            }
        }
        any
    }

    /// Un pas de 1/60 s : départs, vol, impacts et explosions.
    pub fn update<'a>(&mut self, level: &mut Level, mut play: Option<&mut Play<'a>>, mut crowd: Option<&mut Crowd<'a>>) {
        self.cues.clear();
        self.smashed.clear();
        for launch in play.as_deref_mut().map(Play::launches).into_iter().flatten() {
            self.add(launch, &level.solids);
        }
        for launch in crowd.as_deref_mut().map(Crowd::launches).into_iter().flatten() {
            self.add(launch, &level.solids);
        }
        let mut blasts = Vec::new();
        for shot in &mut self.list {
            if shot.wait > 0.0 {
                shot.wait -= STEP;
                continue;
            }
            shot.age += STEP;
            match shot.state {
                State::Flying => {
                    if let Some(blast) = shot.fly(level, play.as_deref_mut(), crowd.as_deref_mut()) {
                        blasts.push((blast, shot.position, shot.launch.owner, None));
                    }
                }
                State::Carried(who, offset) => match shot.carrier(who, play.as_deref(), crowd.as_deref()) {
                    Some(center) => shot.position = (center.0 + offset.0, center.1 + offset.1),
                    // Le corps a disparu : le trait aussi.
                    None => shot.until = 0.0,
                },
                State::Resting => {}
                State::Homing => {
                    if let Some(play) = play.as_deref().filter(|p| p.fighter.alive()) {
                        let to = (play.body.position.0 - shot.position.0, play.body.position.1 - 1.0 - shot.position.1);
                        let far = to.0.hypot(to.1);
                        if far < 2.5 {
                            shot.until = 0.0;
                            self.back.extend(shot.launch.ware.take());
                        } else {
                            shot.position = (shot.position.0 + to.0 / far * HOMING * STEP, shot.position.1 + to.1 / far * HOMING * STEP);
                            shot.rotation += 15.0 * STEP;
                        }
                    }
                }
            }
            let landed = matches!(shot.state, State::Resting | State::Carried(..));
            if shot.launch.ammo.returns && shot.launch.owner == Owner::Player && ((landed && shot.age > 0.5) || shot.age > RECALL) && !matches!(shot.state, State::Homing) {
                (shot.state, shot.until) = (State::Homing, f32::MAX);
            }
            if shot.launch.ammo.trap == Some(Trap::Kit) && matches!(shot.state, State::Resting) {
                shot.until = 0.0;
            } else if shot.armed && shot.until == f32::MAX {
                let cue = shot.spring(level, play.as_deref_mut(), crowd.as_deref_mut());
                self.cues.extend(cue);
            }
            let ammo = &shot.launch.ammo;
            let key = (1 << 40) + u64::from(shot.serial);
            if matches!(shot.state, State::Flying) && !shot.armed && !ammo.hum.is_empty() {
                let speed = shot.velocity.0.hypot(shot.velocity.1);
                noise::push(Noise::Hold { key, bank: Bank::Effects, name: format!("Combat_Weapon_{}_ThrownLoop", ammo.hum), at: Some(shot.position), volume: 1.0, pitch: Some(speed), depth: noise::DEPTH });
            }
            if let Some(hiss) = ammo.hiss.as_ref().filter(|_| ammo.explosion.is_some() && (ammo.trap.is_none() || shot.until < f32::MAX)) {
                noise::hold(key + (1 << 39), Bank::Effects, hiss, shot.position, 1.0);
            }
            // Allumé : en vol, ou mine qui va sauter.
            if let Some(flame) = ammo.flame.as_ref().filter(|_| ammo.explosion.is_some() && (ammo.trap.is_none() || shot.until < f32::MAX)) {
                self.cues.push(Cue { effect: flame.clone(), at: shot.position, age: Some(shot.age) });
                level.glow(shot.position, 5.0, 0.3);
            }
            if let Some(effect) = ammo.shatters.as_ref().filter(|_| shot.age >= shot.until) {
                self.cues.push(Cue { effect: effect.clone(), at: shot.position, age: None });
                self.smashed.push((ammo.classfile.clone(), shot.position));
            }
            if shot.age >= shot.until {
                self.kits.extend(ammo.spawns.iter().map(|who| (who.clone(), shot.position)));
                if let Some(e) = ammo.explosion {
                    blasts.push((e, shot.position, shot.launch.owner, shot.hit));
                    self.cues.push(Cue { effect: ammo.burst.clone(), at: shot.position, age: None });
                    noise::cue(ammo.bang.as_deref().unwrap_or("Blast"), shot.position);
                    if let Some(id) = shot.id {
                        level.forget(id);
                    }
                }
            }
        }
        self.list.retain(|s| s.age < s.until);
        for (blast, at, owner, hit) in blasts {
            level.explode(at, blast.size);
            if let Some(crowd) = crowd.as_deref_mut() {
                crowd.blast(blast, at, owner, &level.solids, hit);
            }
            if let Some(play) = play.as_deref_mut().filter(|_| !(blast.spares && owner == Owner::Player)) {
                play.blast(blast, at, &level.solids, hit == Some(usize::MAX));
            }
        }
    }

    pub fn draw(&self) -> Vec<Fixed> {
        self.list.iter().map(|s| {
            let fade = if s.launch.ammo.explosion.is_some() || s.launch.ammo.trap.is_some() { 1.0 } else { ((s.until - s.age) / 0.5).clamp(0.0, 1.0) };
            let [r, g, b, a] = s.launch.color;
            actors::sprite(s.launch.image, (s.position.0 * UNIT, s.position.1 * UNIT), s.rotation, [r, g, b, a * fade])
        }).collect()
    }

    /// Ce que le joueur, en `position`, peut reprendre : nom et point au-dessus de l'objet (pixels).
    pub fn within(&self, position: Vec2, size: Vec2, accepts: impl Fn(&Ware) -> bool) -> Option<(String, (f32, f32))> {
        self.reach(position, size, accepts).map(|i| {
            let s = &self.list[i];
            let name = s.launch.ware.as_ref().map_or(String::new(), |w| w.0.name.clone());
            (name, (s.position.0 * UNIT, (s.position.1 - s.launch.ammo.length / 2.0) * UNIT))
        })
    }

    pub fn take(&mut self, position: Vec2, size: Vec2, accepts: impl Fn(&Ware) -> bool) -> Option<(Ware, f32)> {
        let i = self.reach(position, size, accepts)?;
        self.list.remove(i).launch.ware
    }

    /// Traits encore entiers ; ceux qui volent tomberont là.
    pub fn left(&self) -> impl Iterator<Item = Left> + '_ {
        // Les pièges du niveau encore tendus reviennent avec lui.
        let whole = self.list.iter().filter(|s| s.until == f32::MAX && (s.launch.ammo.explosion.is_none() || s.launch.ammo.trap.is_some()) && !matches!(s.state, State::Carried(..)) && !(s.armed && s.id.is_some()));
        whole.filter_map(|s| s.launch.ware.as_ref().map(|(w, strength)| Left { classfile: w.classfile.clone(), position: s.position, strength: Some(*strength), rotation: s.rotation, resting: matches!(s.state, State::Resting), armed: s.armed }))
    }

    fn reach(&self, position: Vec2, size: Vec2, accepts: impl Fn(&Ware) -> bool) -> Option<usize> {
        self.list.iter().position(|s| {
            let near = (s.position.0 - position.0).abs() < size.0 / 2.0 + 1.5 && (s.position.1 - position.1).abs() < size.1 / 2.0 + 1.5;
            // Des mâchoires tendues ne se reprennent pas ; une mine, trois secondes après la pose.
            let safe = !s.armed || (s.launch.owner == Owner::Player && s.age > 3.0 && matches!(s.launch.ammo.trap, Some(Trap::Mine { .. })));
            near && safe && s.until == f32::MAX && matches!(s.state, State::Resting) && s.launch.ware.as_ref().is_some_and(|(w, _)| accepts(w))
        })
    }
}

impl Shot {
    fn carrier(&self, who: usize, play: Option<&Play>, crowd: Option<&Crowd>) -> Option<Vec2> {
        if who == usize::MAX { play.map(|p| p.body.position) } else { crowd.and_then(|c| c.center(who)) }
    }

    /// Replié : il ne fait plus rien, et peut se ramasser.
    fn shut(&mut self, level: &mut Level) {
        self.armed = false;
        self.launch.image = self.launch.ammo.closed.unwrap_or(self.launch.image);
        self.launch.color = [0.0, 0.0, 0.0, 1.0];
        if let Some(id) = self.id.take() {
            level.forget(id);
        }
    }

    /// Le piège tendu a-t-il pris quelqu'un ? Il mord, ou s'allume.
    fn spring(&mut self, level: &mut Level, play: Option<&mut Play>, crowd: Option<&mut Crowd>) -> Option<Cue> {
        let (ammo, owner, at) = (self.launch.ammo.clone(), self.launch.owner, self.position);
        // Le joueur ne se prend pas à ses propres pièges.
        let play = play.filter(|_| owner != Owner::Player);
        match ammo.trap? {
            Trap::Kit => None,
            Trap::Mine { near, delay } => {
                if crowd.is_some_and(|c| c.near(at, near, owner)) || play.is_some_and(|p| p.near(at, near)) {
                    self.until = self.age + delay;
                }
                None
            }
            Trap::Jaws => {
                let half = self.launch.image.size.0 / UNIT / 2.0;
                let harm = ammo.harm(self.velocity.0.hypot(self.velocity.1));
                let blow = Blow { way: (0.0, -1.0), ..ammo.blow(harm, at, (at.0, at.1 - 1.0), 0.0, false) };
                let (who, center) = crowd.and_then(|c| c.snap(at, half, owner, &blow)).or_else(|| Some((usize::MAX, play?.snap(at, half, &blow)?)))?;
                self.shut(level);
                // AttachedToTime : il serre la jambe une seconde, puis disparaît.
                self.state = State::Carried(who, (at.0 - center.0, at.1 - center.1));
                self.until = self.age + SNARE_TIME;
                ammo.bite.map(|effect| Cue { effect, at, age: None })
            }
        }
    }

    /// Avance d'un pas ; renvoie l'explosion si l'impact la déclenche.
    fn fly(&mut self, level: &mut Level, play: Option<&mut Play>, crowd: Option<&mut Crowd>) -> Option<Explosion> {
        let ammo = self.launch.ammo.clone();
        self.velocity.1 += if ammo.floats { 0.0 } else { GRAVITY * STEP };
        let slow = 1.0 - ammo.damping * STEP;
        self.velocity = (self.velocity.0 * slow, self.velocity.1 * slow);
        let speed = self.velocity.0.hypot(self.velocity.1);
        if speed < 1e-3 {
            return None;
        }
        let way = (self.velocity.0 / speed, self.velocity.1 / speed);
        // La pointe mène ; ce qui tourne est traité par son centre.
        let lead = if ammo.trap.is_some() {
            ammo.height / 2.0
        } else if ammo.spins || ammo.rolls() { 0.3 } else { ammo.length / 2.0 };
        let (from, move_by) = (self.position, (self.velocity.0 * STEP, self.velocity.1 * STEP));
        let to = (from.0 + move_by.0 + way.0 * lead, from.1 + move_by.1 + way.1 * lead);
        let mut wall = obstacle(&level.solids, from, to);
        // Un piège se pose aussi sur les plateformes.
        if ammo.trap.is_some() && self.velocity.1 > 0.0 {
            let floors = level.solids.iter().enumerate().filter(|(_, s)| s.kind == Kind::TopOnly);
            let tops = floors.filter_map(|(i, s)| s.shape.entry(from, to).filter(|(_, n)| n.1 < -0.5).map(|(t, n)| (i, t, n)));
            wall = wall.into_iter().chain(tops).min_by(|a, b| a.1.total_cmp(&b.1));
        }
        let limit = wall.map_or(1.0, |w| w.1);
        // Un personnage avant le mur ?
        if ammo.trap.is_none() && (!ammo.rolls() || ammo.on_impact) {
            let harm = ammo.harm(speed);
            let mut sight = None;
            let struck = match self.launch.owner {
                Owner::Level => None,
                owner => {
                    // Le camp adverse vise le joueur, puis ses sentinelles.
                    let friend = crowd.as_ref().is_some_and(|c| c.friendly(owner));
                    let hit = play.filter(|_| !friend).and_then(|p| {
                        let (t, o) = p.shot(from, to, limit, harm, &ammo)?;
                        // Le joueur renvoie vers ce qu'il vise.
                        sight = (o == Outcome::Mirrored).then(|| p.sight());
                        Some((usize::MAX, t, o, (0.0, 0.0)))
                    });
                    hit.or_else(|| crowd?.shot(from, to, limit, harm, &ammo, owner))
                }
            };
            if let Some((who, t, outcome, center)) = struck {
                self.position = (from.0 + (to.0 - from.0) * t - way.0 * lead * 0.6, from.1 + (to.1 - from.1) * t - way.1 * lead * 0.6);
                if outcome == Outcome::Mirrored {
                    let back = sight.unwrap_or((-way.0, -way.1));
                    self.velocity = (back.0 * speed, back.1 * speed);
                    self.launch.owner = if who == usize::MAX { Owner::Player } else { Owner::Foe(who) };
                    self.launch.ware = None;
                    return None;
                }
                if ammo.on_impact {
                    (self.until, self.hit) = (0.0, Some(who));
                    return None;
                }
                self.wear();
                self.light();
                if ammo.shatters.is_some() {
                    self.until = 0.0;
                    return None;
                }
                if stays(who, outcome, speed > ammo.stick && ammo.stick > 0.0) {
                    // Planté : il suit le corps et disparaît avec lui.
                    self.state = State::Carried(who, (self.position.0 - center.0, self.position.1 - center.1));
                } else {
                    // Dévié par le bouclier, ou amorti : il retombe.
                    self.velocity = (-self.velocity.0 * 0.15, -self.velocity.1.abs() * 0.1 - 5.0);
                }
                return None;
            }
        }
        // Une caisse cède sous le trait, qui perd de son élan.
        level.vandal = self.launch.owner == Owner::Player;
        if level.pierce(from, (from.0 + (to.0 - from.0) * limit, from.1 + (to.1 - from.1) * limit), speed * ammo.punch) {
            self.velocity = (self.velocity.0 * 0.5, self.velocity.1 * 0.5);
            if ammo.on_impact {
                self.until = 0.0;
                return None;
            }
        }
        match wall {
            None => {
                self.position = (from.0 + move_by.0, from.1 + move_by.1);
                if ammo.trap.is_some() {
                    // Il tombe à plat.
                } else if ammo.spins {
                    self.rotation += 12.0 * STEP * self.velocity.0.signum();
                } else if !ammo.rolls() {
                    self.rotation = way.1.atan2(way.0) + std::f32::consts::FRAC_PI_2;
                }
            }
            Some((_, t, normal)) => {
                let point = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
                if ammo.on_impact {
                    self.until = 0.0;
                    return None;
                }
                if ammo.shatters.is_some() {
                    self.position = point;
                    self.until = 0.0;
                }
                if let Some(zone) = Polygon::rectangle(point, (0.6, 0.6), 0.0) {
                    level.batter(&[zone], speed * ammo.punch);
                }
                self.light();
                self.position = (point.0 - way.0 * lead * 0.7, point.1 - way.1 * lead * 0.7);
                if ammo.trap.is_some() {
                    if normal.1 < -0.5 && (speed < 25.0 || (ammo.stick > 0.0 && speed > ammo.stick)) {
                        self.state = State::Resting;
                        self.velocity = (0.0, 0.0);
                        self.rotation = normal.1.atan2(normal.0) + std::f32::consts::FRAC_PI_2;
                        let half = ammo.height / 2.0;
                        self.position = (point.0 + normal.0 * half, point.1 + normal.1 * half);
                    } else {
                        self.rebound(normal, ammo.bounce);
                    }
                } else if ammo.rolls() {
                    if speed > 5.0 {
                        ammo.bounces(normal, speed, point);
                    }
                    self.rebound(normal, ammo.bounce);
                } else if ammo.stick > 0.0 && speed > ammo.stick {
                    ammo.sticks(point);
                    self.wear();
                    // La pointe entre dans le mur, même si l'arme tournait.
                    self.rotation = way.1.atan2(way.0) + std::f32::consts::FRAC_PI_2;
                    self.state = State::Resting;
                } else if speed < 12.0 && normal.1 < -0.5 {
                    self.state = State::Resting;
                    // Couché le long du sol.
                    self.rotation = normal.1.atan2(normal.0) + std::f32::consts::PI;
                } else {
                    if speed > 5.0 {
                        ammo.bounces(normal, speed, point);
                    }
                    self.rebound(normal, ammo.bounce);
                    if ammo.vanishes {
                        self.until = self.age + 0.05;
                    }
                }
            }
        }
        // Tombé hors du niveau.
        if self.age > 20.0 {
            self.until = self.age;
        }
        None
    }

    /// Le premier choc allume la mèche d'un trait explosif.
    fn light(&mut self) {
        if let Some(time) = self.launch.ammo.after_hit {
            self.until = self.until.min(self.age + time);
        }
    }

    fn rebound(&mut self, normal: Vec2, bounce: f32) {
        let into = self.velocity.0 * normal.0 + self.velocity.1 * normal.1;
        let along = (self.velocity.0 - into * normal.0, self.velocity.1 - into * normal.1);
        self.velocity = (along.0 * 0.7 - into * normal.0 * bounce, along.1 * 0.7 - into * normal.1 * bounce);
        self.position = (self.position.0 + normal.0 * 0.05, self.position.1 + normal.1 * 0.05);
    }

    /// Un choc coûte un point de solidité ; à zéro, le trait est brisé.
    fn wear(&mut self) {
        let left = self.launch.ware.as_mut().map(|(ware, strength)| {
            *strength -= 1.0;
            ware.strength <= 0.0 || *strength > 0.0
        });
        if left != Some(true) {
            self.until = self.until.min(self.age + BROKEN_TIME);
        }
    }
}

/// Le trait reste-t-il planté dans sa cible ?
fn stays(who: usize, outcome: Outcome, fast: bool) -> bool {
    who != usize::MAX && fast && matches!(outcome, Outcome::Hurt | Outcome::Killed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat;
    use crate::physics::Kind;

    fn arrow() -> Ammo {
        Ammo { clash: String::new(), thud: "", hum: String::new(), bang: None, hiss: None,
            classfile: String::new(), speed: 200.0, damage: 12.0, slow: 50.0, fast: 200.0, stick: 30.0, bounce: 0.3, spins: false, damping: 1.0, floats: false, forced: false, keeps: false, godsbane: false,
            length: 2.5, punch: 1.0, shield_damage: 1.0, fire: false, vanishes: false, number: 1, explosion: None, on_impact: false, after_hit: None, spawns: None, trap: None,
            returns: false, closed: None, height: 1.0, burst: String::new(), bite: None, flame: None, lit_in_hand: false, shatters: None,
        }
    }

    #[test]
    fn degats_selon_la_vitesse() {
        let a = arrow();
        assert_eq!((a.harm(40.0), a.harm(50.0), a.harm(200.0), a.harm(300.0)), (0.0, 12.0, 24.0, 24.0));
    }

    #[test]
    fn visee_qui_compense_la_chute() {
        let a = arrow();
        let angle = a.aim((0.0, 0.0), (40.0, 0.0));
        let path = a.path((0.0, 0.0), (200.0 * angle.cos(), -200.0 * angle.sin()), &[]);
        let near = path.iter().min_by(|p, q| (p.0 - 40.0).abs().total_cmp(&(q.0 - 40.0).abs())).unwrap();
        assert!(near.1.abs() < 1.0, "{near:?}");
    }

    #[test]
    fn mur_qui_abrite_du_souffle() {
        let blast = Explosion { size: 13.0, damage: 35.0, force: 15.0, fire: false, spares: false, boats: false, godsbane: false, fuse: 2.0 };
        let wall = Solid { shape: Polygon::rectangle((3.0, 0.0), (1.0, 10.0), 0.0).unwrap(), kind: Kind::Plain, climbable: false, motion: (0.0, 0.0), lift: false, surface: Default::default() };
        let hurt = |solids: &[Solid]| combat::blown(blast, (0.0, 0.0), (6.5, 0.0), solids, false).map(|(b, _)| b.damage);
        assert!((hurt(&[]).unwrap() - 35.0).abs() < 0.01);
        assert!(hurt(&[wall]).is_none());
        assert!(combat::blown(blast, (0.0, 0.0), (14.0, 0.0), &[], false).is_none());
        // Touché de plein fouet : les dégâts de la fiche, sans calcul de distance.
        assert_eq!(combat::blown(blast, (0.0, 0.0), (1.0, 0.0), &[], true).unwrap().0.damage, 35.0);
    }
}
