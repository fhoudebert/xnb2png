//! Le joueur en mouvement : CFunc.Movement (course, marche, saut) sur la physique portée.
use crate::actors::{self, Fixed, Hero, Limb, Look, Npc, Outline};
use crate::beasts::{Beast, Order};
use crate::character::Traits;
use crate::combat::{self, Blow, Fighter, Guard, Moves, Outcome, Stance, Target, Wants};
use crate::equipment::Equipment;
use crate::scene::Frame;
use crate::level::UNIT;
use crate::inventory::{Potion, Ware};
use crate::physics::{underfoot, Body, Intent, Kind, Polygon, Solid, Surface, Touch, Vec2, STEP};
use crate::water::{self, Pool};
use crate::noise;
use crate::shots::{Ammo, Explosion, Launch, Owner, SNARE_TIME};
use crate::player::Player;

// Valeurs par défaut de CharacterClass, que Player.xml ne change pas.
const FORCE: f32 = 4465.0;
const AIR: f32 = 0.5;
const DOWN: f32 = 0.5;
const JUMP: f32 = 5.5;
const TURN: f32 = 2.0;
const CLIMB: f32 = 2.5;
const MAX_RUN: f32 = 15.0;
const SPRINT: f32 = 0.2;
const MAX_SPRINT: f32 = 45.0;
const MAX_WALK: f32 = 7.0;
const MAX_CROUCH: f32 = 7.0;
const MAX_AIR: f32 = 10.0;
const MAX_DOWN: f32 = 10.0;
const MAX_CLIMB_UP: f32 = 4.0;
const MAX_CLIMB_DOWN: f32 = 6.0;

/// Indices dans Hero::anims (voir actors::HERO_ANIMATIONS).
/// UseAnimation des pièges.
const PLACE: &str = "place-trap";
/// Force qui emporte le joueur vers l'Olympe.
const LIFT: f32 = 500.0;
const STAND: usize = 0;
const WALK: usize = 1;
const RUN: usize = 2;
const RISE: usize = 3;
const FALL: usize = 4;
const CLIMBING: usize = 5;
const CLIMB_IDLE: usize = 6;
const CROUCH_IDLE: usize = 7;
const CROUCH_WALK: usize = 8;

#[derive(Clone, Copy, Default)]
pub struct Input {
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub walk: bool,
    /// Vrai au seul pas où la touche de saut vient d'être enfoncée.
    pub jump: bool,
    /// La touche de saut est tenue (pour descendre d'une plateforme).
    pub jump_held: bool,
    /// Bouclier levé tant que la touche est tenue.
    pub shield: bool,
    /// Un appui arme le coup, qui part dès qu'il est chargé. Haut et Bas l'orientent.
    pub attack: bool,
    /// Lancer l'arme en main (ou tirer) : vrai au pas de l'appui.
    pub throw: bool,
    /// Point visé à la souris, en unités du monde ; None au clavier.
    pub target: Option<Vec2>,
    /// Mouvement du viseur : au-delà de 1, le coup monte (négatif) ou descend.
    pub swipe: f32,
    /// La touche d'attaque ou de lancer est tenue.
    pub hold: bool,
    /// Rouler, tant que la touche est tenue.
    pub roll: bool,
    /// HoldJump : relâcher la touche de saut l'écourte.
    pub short_hops: bool,
}

/// RollLeftTime et RollRightTime : une roulade, ou une brasse lancée dans l'eau.
#[derive(Clone, Copy)]
struct Tumble {
    until: f32,
    /// Direction : l'horizontale à terre, n'importe laquelle dans l'eau.
    way: Vec2,
    wet: bool,
}

/// Durée d'une roulade, de la brasse lancée, et répit entre deux (NextRoll).
const TUMBLE: f32 = 0.6;
const DASH: f32 = 0.4;
const TUMBLE_EVERY: f32 = 1.0;
/// Maxspeed_Roll et ForceMultiply_Roll.
pub const MAX_TUMBLE: f32 = 19.0;
pub const TUMBLE_FORCE: f32 = 3.0;

/// Le joueur changé en bête.
struct Guise<'a> {
    npc: &'a Npc,
    beast: Beast,
    animation: Player<'a>,
    ground: Option<Vec2>,
    next_jump: f32,
}

/// Le joueur devenu géant (village-end\\player-giant).
struct Titan<'a> {
    npc: &'a Npc,
    look: Look,
    /// AnimationScale : il grandit.
    grown: f32,
    /// DisableAirControl : un coup reçu le laisse une seconde sans commandes.
    adrift: f32,
    ground: Option<Vec2>,
}

/// Le joueur en selle.
struct Ride {
    /// Rang de la monture dans la foule.
    who: usize,
    order: Order,
    /// Temps qu'il reste pour se mettre en selle, ou pour en descendre.
    up: f32,
    down: Option<f32>,
}

/// Vitesse au-delà de laquelle un choc ne pousse plus le joueur.
const FLUNG: f32 = 30.0;
/// ForceMultiply_Jump de deer_player.
const BOUND: f32 = 7.0;

pub struct Play<'a> {
    guise: Option<Guise<'a>>,
    titan: Option<Titan<'a>>,
    /// Ce que regarde le géant.
    pub focus: Option<Vec2>,
    ride: Option<Ride>,
    /// Eaux du niveau ; s'il nage, jusqu'à quand il en a l'air, et s'il vient d'y entrer.
    pub pools: Vec<Pool>,
    swimming: bool,
    dry_at: f32,
    pub splashed: bool,
    hero: &'a Hero,
    pub body: Body,
    animation: Player<'a>,
    size: (f32, f32),
    facing_left: bool,
    time: f32,
    on_ground: bool,
    was_on_ground: bool,
    /// Tangente du sol, vers la droite.
    tangent: (f32, f32),
    last_ground: f32,
    /// Mur tenu : -1 à gauche, 1 à droite, et l'instant où l'oublier.
    wall: f32,
    wall_until: f32,
    /// Mur non escaladable touché à gauche, à droite : on ne pousse pas contre lui.
    against: [bool; 2],
    jumping_down: bool,
    drop_until: f32,
    next_jump: f32,
    last_velocity_x: f32,
    /// Accroupissement imposé par un plafond.
    forced_until: f32,
    under_ceiling: bool,
    /// PlaySpeedMultiplier de l'animation des jambes.
    pace: f32,
    pub fighter: Fighter<'a>,
    /// Pose du dernier pas.
    stance: Stance<'a>,
    attack_held: bool,
    /// Objet en main et sa solidité, à rendre au trait lancé.
    pub held: Option<(Ware, f32)>,
    /// L'objet en main vient d'être lancé.
    pub spent: bool,
    outbox: Vec<Launch>,
    /// Il vient de se servir de la fiole ou de la trousse qu'il tient.
    pub using: bool,
    target: Option<Vec2>,
    /// Piège qu'il pose : depuis quand, et s'il a déjà quitté sa main.
    placing: Option<(f32, bool)>,
    /// Ce que le joueur porte.
    pub gear: Equipment,
    /// Usure de l'arme depuis la dernière lecture.
    pub wear: f32,
    /// Il monte vers l'Olympe, depuis ce temps.
    pub rising: Option<f32>,
    /// Geste imposé par un scénario, et le temps qu'il lui reste.
    pose: Option<(&'static str, f32)>,
    /// Poussée reçue, appliquée au pas suivant.
    pub push: (f32, f32),
    tumble: Option<Tumble>,
    next_tumble: f32,
    /// JumpRolls : il a déjà roulé en l'air depuis qu'il a quitté le sol.
    air_tumbled: bool,
    /// Attaque demandée pendant la roulade, qui part à son terme.
    eager: bool,
    /// PosiedonSymbol : une roulade en l'air le relance.
    pub tide_blessed: bool,
}

impl<'a> Play<'a> {
    /// Reprend une partie enregistrée accroupi, peut-être sous un plafond bas.
    pub fn crouch(&mut self) {
        (self.on_ground, self.body.crouched) = (true, true);
    }

    pub fn new(hero: &'a Hero) -> Option<Self> {
        let s = &hero.spawn;
        let position = (s.position.0 / UNIT, s.position.1 / UNIT);
        // Densité du corps : Class.Density (0,5) / 2.
        let mut body = Body::character(position, s.size.0, s.size.1, 0.25)?;
        body.hero = true;
        let mut animation = Player::new(&hero.anims, STAND);
        let (anim, k, local) = animation.update(0.0);
        let stance = Stance { main: Frame { anim, k, poses: anim.world(k, &local) }, blend: None };
        Some(Play {
            hero,
            pools: vec![],
            swimming: false,
            dry_at: 0.0,
            splashed: false,
            guise: None,
            titan: None,
            focus: None,
            ride: None,
            body,
            animation,
            size: s.size,
            facing_left: s.facing_left,
            time: 0.0,
            on_ground: false,
            was_on_ground: false,
            tangent: (1.0, 0.0),
            last_ground: f32::MIN,
            wall: 0.0,
            wall_until: 0.0,
            against: [false; 2],
            jumping_down: false,
            drop_until: 0.0,
            next_jump: 0.0,
            last_velocity_x: 0.0,
            forced_until: 0.0,
            under_ceiling: false,
            pace: 1.0,
            fighter: { let mut f = Fighter::new(hero.moves(), hero.traits()); f.hero = true; f },
            stance,
            attack_held: false,
            held: None,
            spent: false,
            outbox: vec![],
            using: false,
            target: None,
            placing: None,
            gear: Equipment::default(),
            wear: 0.0,
            push: (0.0, 0.0),
            rising: None,
            pose: None,
            tumble: None,
            next_tumble: 0.0,
            air_tumbled: false,
            eager: false,
            tide_blessed: false,
        })
    }

    /// Position en pixels.
    pub fn position(&self) -> (f32, f32) {
        (self.body.position.0 * UNIT, self.body.position.1 * UNIT)
    }

    /// Taille du corps, en unités.
    pub fn size(&self) -> Vec2 {
        self.size
    }

    pub fn on_ground(&self) -> bool {
        self.on_ground
    }

    /// Distance à laquelle on l'entend : ses pas s'il court, ses sauts, ses coups. Marcher ne fait pas de bruit.
    pub fn noise(&self) -> f32 {
        let (x, y) = self.body.velocity;
        if !self.on_ground {
            return if y < -20.0 && self.wall == 0.0 { 50.0 } else { 0.0 };
        }
        let steps = if x.abs() > 8.0 && (!self.body.crouched || self.tumbling()) { 23.0 * x.abs() / 15.0 } else { 0.0 };
        if self.fighter.striking { steps.max(20.0) } else { steps }
    }

    /// Il roule, à terre ou en l'air.
    pub fn tumbling(&self) -> bool {
        self.tumble.is_some_and(|t| !t.wet)
    }

    /// RollLeft et RollRight : part en roulade du côté demandé, sinon devant soi.
    fn roll(&mut self, input: Input) {
        if let Some(t) = self.tumble.filter(|t| t.until <= self.time) {
            self.tumble = None;
            if !t.wet {
                self.body.velocity.0 = self.body.velocity.0.clamp(-MAX_RUN, MAX_RUN);
            }
        }
        if self.on_ground || self.wall != 0.0 {
            self.air_tumbled = false;
        }
        let free = self.tumble.is_none() && self.next_tumble < self.time && self.fighter.nimble() && !input.shield && self.placing.is_none();
        if !input.roll || !free {
            return;
        }
        let side = |less: bool, more: bool| f32::from(u8::from(more)) - f32::from(u8::from(less));
        let ahead = if self.facing_left { -1.0 } else { 1.0 };
        let way = (side(input.left, input.right), side(input.up || input.jump_held, input.down));
        let deep = self.swimming && self.wall == 0.0;
        let aloft = !self.on_ground && !deep;
        if aloft && (!self.tide_blessed || self.air_tumbled || self.wall != 0.0) {
            return;
        }
        if way.0 != 0.0 && self.target.is_none() {
            self.facing_left = way.0 < 0.0;
        }
        self.next_tumble = self.time + TUMBLE_EVERY;
        self.fighter.drop_guard();
        if deep {
            let to = self.target.map_or((ahead, 0.0), |t| (t.0 - self.body.position.0, t.1 - self.body.position.1));
            let way = if way == (0.0, 0.0) { to } else { way };
            let long = way.0.hypot(way.1).max(0.1);
            self.tumble = Some(Tumble { until: self.time + DASH, way: (way.0 / long, way.1 / long), wet: true });
            noise::cue("FX_Swimming_Dash", self.body.position);
            return;
        }
        let along = if way.0 == 0.0 { ahead } else { way.0 };
        self.tumble = Some(Tumble { until: self.time + TUMBLE, way: (along, 0.0), wet: false });
        if aloft {
            // JumpRollTest : un second élan, là où on le dirige.
            self.air_tumbled = true;
            self.body.velocity.1 = 0.0;
            self.push.0 += way.0 * FORCE * JUMP * 0.3;
            self.push.1 -= if input.down { 0.0 } else { FORCE * JUMP };
            self.next_jump = self.time + 0.3;
            self.fighter.leap(Surface::default());
        } else {
            self.fighter.douse();
            noise::cue("Movement_Roll", self.body.position);
        }
    }

    pub fn on_wall(&self) -> bool {
        self.wall != 0.0
    }

    /// Nage : rien d'autre ne le meut, sauf accroché à un mur. Vrai s'il est dans l'eau.
    fn swim(&mut self, input: Input) -> bool {
        let deep = water::depth(&self.pools, self.body.position, self.size.1).map(|d| d.0).filter(|d| *d > 0.0);
        if deep.is_some() {
            if !self.swimming {
                self.splashed = true;
                noise::cue(if self.on_ground { "FX_Water_WalkInto" } else { "FX_Water_JumpInto" }, self.body.position);
            }
            (self.swimming, self.dry_at) = (true, self.time + 0.25);
            self.fighter.douse();
        }
        // InWaterAnimation tient un quart de seconde hors de l'eau.
        if self.swimming && (self.dry_at <= self.time || self.wall != 0.0) {
            self.swimming = false;
            noise::cue("FX_Water_Surfacing", self.body.position);
        }
        self.fighter.muffled = self.swimming;
        let Some(deep) = deep.filter(|_| self.wall == 0.0) else { return false };
        let way = |less: bool, more: bool| f32::from(u8::from(more)) - f32::from(u8::from(less));
        let way = (way(input.left, input.right), way(input.up || input.jump_held, input.down));
        if way.0 != 0.0 && input.target.is_none() {
            self.facing_left = way.0 < 0.0;
        }
        water::swim(&mut self.body, deep, way, FORCE, self.size);
        if let Some(t) = self.tumble.filter(|t| t.wet) {
            self.body.force = (self.body.force.0 + t.way.0 * FORCE * TUMBLE_FORCE, self.body.force.1 + t.way.1 * FORCE * TUMBLE_FORCE);
        }
        self.body.crouched = false;
        self.body.intent = Intent { up: input.up, down: input.down, airborne: true, ..self.body.intent };
        true
    }

    /// Ce qu'il a sous les pieds.
    fn ground_kind(&self, solids: &[Solid]) -> Surface {
        underfoot(solids, self.body.position.0, self.body.position.1 + self.size.1 / 2.0)
    }

    fn movement(&mut self, solids: &[Solid], mut input: Input) {
        if self.on_ground && !self.was_on_ground {
            self.body.velocity.0 = self.last_velocity_x;
        }
        self.was_on_ground = self.on_ground;
        if self.wall_until < self.time {
            self.wall = 0.0;
        }
        // Sur un mur, la direction est maintenue sans appui.
        if self.wall < 0.0 && !input.right && !input.jump {
            input.left = true;
        }
        if self.wall > 0.0 && !input.left && !input.jump {
            input.right = true;
        }
        let holding_wall = (self.wall < 0.0 && input.left) || (self.wall > 0.0 && input.right);

        // Bas + saut : on se laisse tomber à travers plateformes et échelles.
        // Le jeu lit la touche tenue : l'appui compte même si le sol manque un instant.
        if (input.jump || input.jump_held) && input.down {
            let grounded = self.on_ground || self.wall != 0.0 || self.time - self.last_ground <= 0.2;
            if !self.jumping_down && grounded {
                self.drop_until = self.time + 0.25;
                self.on_ground = false;
                self.wall = 0.0;
            }
            self.jumping_down = true;
        } else if self.drop_until < self.time {
            self.jumping_down = false;
        }

        // CFunc : sous un plafond trop bas, on s'accroupit de soi-même.
        if self.on_ground && (self.under_ceiling || (self.body.crouched && self.body.head_blocked(solids, self.size.0))) {
            self.forced_until = self.time + 0.25;
        }
        let forced = self.forced_until > self.time;
        let tumble = self.tumble.filter(|t| !t.wet).map(|t| t.way.0);
        if tumble.is_some() {
            (input.left, input.right) = (false, false);
        }
        let crouching = self.on_ground && (input.down || forced) || tumble.is_some();
        let v = self.body.velocity;
        let mut force = (0.0_f32, 0.0_f32);
        let mut sprinting = false;
        if let Some(way) = tumble.filter(|way| self.on_ground && v.0 * way < MAX_TUMBLE) {
            force.0 = way * FORCE * TUMBLE_FORCE;
        }
        for (held, dir) in [(input.left, -1.0_f32), (input.right, 1.0)] {
            if !held {
                continue;
            }
            // À la souris, il regarde le viseur et peut reculer.
            if input.target.is_none() || self.wall != 0.0 {
                self.facing_left = dir < 0.0;
            }
            // AgainstLeftWall, AgainstRightWall : pousser le tiendrait suspendu par frottement.
            if self.against[usize::from(dir > 0.0)] {
                continue;
            }
            let along = v.0 * dir;
            let limited = |max: f32| (if along < -2.0 { FORCE } else { 0.0 }) + if along < max { FORCE } else { 0.0 };
            let push = if !self.on_ground {
                if along < MAX_AIR { FORCE * AIR } else { 0.0 }
            } else if crouching {
                limited(MAX_CROUCH)
            } else if input.walk {
                limited(MAX_WALK)
            } else if along > 0.0 && v.0.hypot(v.1) > MAX_RUN {
                // Sprint : toujours actif au clavier, il accélère tant qu'on insiste.
                sprinting = true;
                if v.0.hypot(v.1) < MAX_SPRINT { FORCE * SPRINT } else { 0.0 }
            } else if along < -8.0 {
                FORCE * TURN
            } else if along < MAX_RUN {
                FORCE
            } else {
                0.0
            };
            force.0 += push * dir;
        }
        if input.up {
            if holding_wall && v.1 > -MAX_CLIMB_UP {
                force.1 -= FORCE * CLIMB;
            }
        } else if input.down {
            if holding_wall {
                if self.next_jump < self.time && v.1 < MAX_CLIMB_DOWN {
                    force.1 += FORCE * CLIMB;
                }
            } else if !self.on_ground && !self.jumping_down && v.1 < MAX_DOWN {
                force.1 += FORCE * DOWN;
            }
        }
        if input.short_hops && !self.on_ground && !input.jump_held && self.next_jump > self.time && self.next_tumble < self.time && v.1 < 0.0 {
            self.body.velocity.1 *= 0.85;
        }
        // AllowJump reste vrai 0,2 s après avoir quitté le sol ou le mur.
        if input.jump && !forced && !self.jumping_down && self.time - self.last_ground <= 0.2 && self.next_jump < self.time {
            self.body.velocity.1 = 0.0;
            force.1 = -FORCE * JUMP;
            if self.wall != 0.0 {
                force.0 = 0.0;
                self.wall = 0.0;
            }
            self.next_jump = self.time + 0.3;
            self.fighter.leap(self.ground_kind(solids));
            self.on_ground = false;
            self.was_on_ground = false;
            self.last_ground = f32::MIN;
        }
        if self.on_ground && self.wall == 0.0 {
            // La force suit la pente.
            let size = force.0.hypot(force.1) * if force.0 > 0.0 { 1.0 } else { -1.0 };
            force = (size * self.tangent.0, size * self.tangent.1);
            if force.1 < 0.0 && sprinting {
                // Le jeu multiplie force.1 par 1,65 : trop peu dès 10°. On annule la pesanteur le long
                // de la pente, et le sprint y accélère comme sur le plat.
                let pull = self.body.weight() * self.tangent.1.abs() * size.signum();
                force = (force.0 + pull * self.tangent.0, force.1 + pull * self.tangent.1);
            } else if force.1 < 0.0 {
                force.1 *= 0.5;
            }
            if force.0 == 0.0 {
                // Retient le personnage sur une pente.
                if self.tangent.1 > 0.25 {
                    force = (-FORCE * 0.1 * self.tangent.0, 0.0);
                } else if self.tangent.1 < -0.25 {
                    force = (FORCE * 0.1 * self.tangent.0, 0.0);
                }
            }
        }
        self.body.force = force;
        self.body.crouched = crouching;
        self.body.intent = Intent {
            up: input.up,
            down: input.down,
            jumping_down: self.jumping_down,
            airborne: !self.on_ground,
            holding_wall,
            on_top_only: self.body.intent.on_top_only,
        };
    }

    /// SetPlayer : il prend le corps de `npc`, à la même place et dans le même état.
    pub fn transform(&mut self, npc: &'a Npc) {
        let moves = self.hero.moves_of(npc);
        let Some(base) = moves.find("base") else { return };
        let (from, size) = (self.body.position, npc.spawn.size);
        let at = (from.0, from.1 + (self.size.1 - size.1) / 2.0 - 0.1);
        let Some(mut body) = Body::character(at, size.0, size.1, npc.traits.wild.density / 2.0) else { return };
        body.hero = true;
        let beast = Beast::new(npc.look.kind, npc.traits.wild.clone(), "STATIONARY", at, 0);
        self.guise = Some(Guise { npc, beast, animation: Player::new(moves.anims, base), ground: None, next_jump: 0.0 });
        (self.body, self.size, self.wall) = (body, size, 0.0);
        self.fighter.sober();
    }

    /// Il redevient lui-même.
    pub fn revert(&mut self) {
        let size = self.hero.spawn.size;
        if self.guise.take().is_some() {
            let (x, y) = self.body.position;
            if let Some(mut body) = Body::character((x, y - (size.1 - self.size.1) / 2.0), size.0, size.1, 0.25) {
                body.hero = true;
                self.body = body;
            }
            self.size = size;
        }
    }

    pub fn transformed(&self) -> bool {
        self.guise.is_some()
    }

    /// VillageZeus.cs : il devient le géant `npc`, les pieds où ils étaient, en armes ou les mains vides.
    pub fn swell(&mut self, npc: &'a Npc, armed: bool, grown: f32) {
        let moves = self.hero.moves_of(npc);
        let (Some(idle), (x, y), size) = (moves.find("idle"), self.body.position, npc.spawn.size) else { return };
        let at = (x, y + (self.size.1 - size.1) / 2.0 - 0.1);
        let Some(mut body) = Body::character(at, size.0, size.1, npc.traits.wild.density / 2.0) else { return };
        (body.hero, body.giant) = (true, true);
        (self.body, self.size, self.wall, self.pose, self.ride, self.guise) = (body, size, 0.0, None, None, None);
        (self.animation, self.fighter) = (Player::new(moves.anims, idle), Fighter::new(moves, &npc.traits));
        self.gear = if armed { npc.gear.clone() } else { Equipment::default() };
        self.held = None;
        self.titan = Some(Titan { npc, look: npc.look.clone(), grown: 0.0, adrift: 0.0, ground: None });
        self.grow(grown);
    }

    /// Le voici à cette fraction de sa taille.
    pub fn grow(&mut self, grown: f32) {
        if let Some(titan) = &mut self.titan {
            titan.grown = (titan.grown + grown).min(1.0);
            titan.look.resize(titan.npc.look.size() * titan.grown);
        }
    }

    /// Changé en bête.
    pub fn beastly(&self) -> bool {
        self.guise.is_some()
    }

    /// La tête sous l'eau (InWater).
    pub fn under_water(&self) -> bool {
        self.swimming
    }

    pub fn titanic(&self) -> bool {
        self.titan.is_some()
    }

    pub fn grown(&self) -> bool {
        self.titan.as_ref().is_some_and(|t| t.grown >= 1.0)
    }

    /// Le geste imposé dure-t-il encore ?
    pub fn posing(&self) -> bool {
        self.pose.is_some()
    }

    /// Un pas de géant : il marche, face à son adversaire, sans sauter ni grimper.
    fn tread(&mut self, solids: &[Solid], mut input: Input) {
        self.pose = self.pose.map(|(name, left)| (name, left - STEP)).filter(|p| p.1 > 0.0);
        if !self.fighter.alive() || self.pose.is_some() {
            input = Input::default();
        }
        let push = std::mem::take(&mut self.push);
        let hands = self.gear.arms.hands;
        let moves = self.moves();
        let Some(titan) = &mut self.titan else { return };
        titan.adrift = if push == (0.0, 0.0) { titan.adrift - STEP } else { 1.0 };
        let way = if titan.adrift > 0.0 { 0.0 } else { f32::from(u8::from(input.right)) - f32::from(u8::from(input.left)) };
        // ControlsFunc.SetFocus : sans rien à regarder, il regarde où il va.
        let gaze = self.focus.map(|f| f.0 - self.body.position.0).filter(|d| d.abs() > 1.0).unwrap_or(way);
        if gaze != 0.0 && self.fighter.alive() && !self.fighter.striking {
            self.facing_left = gaze < 0.0;
        }
        self.body.force = (self.body.force.0 + push.0, self.body.force.1 + push.1);
        self.body.intent = Intent { jumping_down: true, ..Intent::default() };
        if let Some((tx, ty)) = titan.ground.filter(|_| way != 0.0 && self.body.velocity.0 * way < MAX_RUN) {
            let force = titan.npc.traits.wild.force * way;
            self.body.force = (self.body.force.0 + force * tx, self.body.force.1 + force * ty);
        }
        let touches = self.body.step(solids, STEP);
        titan.ground = touches.iter().find(|t| t.normal.1 < -0.3).map(|t| (-t.normal.1, t.normal.0));
        (self.on_ground, self.was_on_ground) = (titan.ground.is_some(), self.on_ground);
        if self.on_ground {
            self.last_ground = self.time;
        }
        let speed = self.body.velocity.0;
        let back = (speed < 0.0) != self.facing_left;
        let gait = if self.time - self.last_ground > 0.4 { "jump-down" } else if speed.abs() < 1.0 { "idle" } else if back { "walkback" } else { "walk" };
        self.pace = if speed.abs() < 1.0 || self.pose.is_some() { 1.0 } else { speed.abs() / MAX_WALK / titan.npc.look.size() };
        let fall = self.fighter.choose_fall(self.body.position, self.facing_left, solids).map(|_| "die-forward");
        let next = fall.or(self.pose.map(|p| p.0)).unwrap_or(gait);
        if let Some(next) = moves.find(next) {
            self.animation.transition_to(next, 0.1);
        }
        input.attack &= !hands;
        self.target = None;
        self.upper_body(solids, Input { throw: false, target: None, ..input });
    }

    /// Ses gestes, d'homme ou de géant.
    fn moves(&self) -> Moves<'a> {
        self.titan.as_ref().map_or_else(|| self.hero.moves(), |t| self.hero.moves_of(t.npc))
    }

    /// Sa fiche.
    fn traits(&self) -> &'a Traits {
        self.titan.as_ref().map_or_else(|| self.hero.traits(), |t| &t.npc.traits)
    }

    /// Un pas dans la peau d'une bête : courir et sauter, rien d'autre.
    fn prowl(&mut self, solids: &[Solid], input: Input) {
        let Some(mut guise) = self.guise.take() else { return };
        let moves = self.hero.moves_of(guise.npc);
        let alive = self.fighter.alive();
        self.fighter.burn(self.hero.traits(), self.facing_left, true);
        self.fighter.act(Wants::default(), &self.gear.arms, "", false, &self.animation);
        let way = f32::from(u8::from(input.right)) - f32::from(u8::from(input.left));
        // Bas + saut : à travers la plateforme.
        if input.down && (input.jump || input.jump_held) && guise.ground.is_some() {
            self.drop_until = self.time + 0.25;
        }
        let drops = self.drop_until > self.time;
        let jump = input.jump && !drops && guise.ground.is_some() && guise.next_jump < self.time;
        if jump {
            guise.next_jump = self.time + 0.3;
        }
        guise.beast.hobbled = self.fighter.snared();
        let push = std::mem::take(&mut self.push);
        self.body.force = (self.body.force.0 + push.0, self.body.force.1 + push.1);
        self.body.intent = Intent { down: input.down, jumping_down: drops, ..Intent::default() };
        guise.ground = guise.beast.ride(&mut self.body, guise.ground, &mut self.facing_left, (if alive { way } else { 0.0 }, input.walk, jump.then_some(BOUND)), solids, moves);
        self.stance = guise.beast.animate(&mut guise.animation, moves, &self.body, guise.ground, self.facing_left, alive);
        let (x, feet) = (self.body.position.0, self.body.position.1 + self.size.1 / 2.0);
        (self.fighter.at, self.fighter.stepped) = (self.body.position, guise.animation.trigger.take());
        self.fighter.tread(|| underfoot(solids, x, feet));
        (self.on_ground, self.wall) = (guise.ground.is_some(), 0.0);
        self.guise = Some(guise);
    }

    /// AIInteract : il se met en selle.
    pub fn mount(&mut self, who: usize) {
        if self.fighter.alive() && self.guise.is_none() && self.ride.is_none() {
            self.ride = Some(Ride { who, order: Order { left: self.facing_left, ..Order::default() }, up: self.length("riding-mount"), down: None });
            (self.wall, self.body.crouched) = (0.0, false);
        }
    }

    /// Il descend, si la monture ne va pas trop vite.
    pub fn dismount(&mut self) {
        let down = self.length("riding-dismount");
        if let Some(ride) = self.ride.as_mut().filter(|r| r.up <= 0.0 && r.down.is_none()) {
            if self.body.velocity.0.abs() <= 10.0 {
                ride.down = Some(down);
            }
        }
    }

    pub fn steed(&self) -> Option<usize> {
        self.ride.as_ref().map(|r| r.who)
    }

    /// Ce qu'il demande à cette monture, une fois en selle.
    pub fn order(&self, who: usize) -> Option<Order> {
        let ride = self.ride.as_ref().filter(|r| r.who == who)?;
        let free = ride.up <= 0.0 && ride.down.is_none() && self.fighter.alive();
        Some(if free { ride.order } else { Order { left: ride.order.left, ..Order::default() } })
    }

    /// Où la selle le porte, à quelle vitesse, et le côté où nage la monture ; None : elle n'est plus.
    pub fn sit(&mut self, seat: Option<(Vec2, Vec2, Option<bool>)>) {
        let Some((at, speed, left)) = seat else {
            self.ride = None;
            return;
        };
        let Some(ride) = &self.ride else { return };
        // En se hissant, il rejoint la selle peu à peu.
        let u = if ride.up > 0.0 { 0.1 } else { 1.0 };
        let p = self.body.position;
        (self.body.position, self.body.velocity) = ((p.0 + (at.0 - p.0) * u, p.1 + (at.1 - p.1) * u), speed);
        self.facing_left = left.unwrap_or(self.facing_left);
    }

    /// Un pas en selle : les jambes guident, les bras se battent.
    fn canter(&mut self, solids: &[Solid], mut input: Input) {
        let way = f32::from(u8::from(input.right)) - f32::from(u8::from(input.left));
        let lift = f32::from(u8::from(input.down)) - f32::from(u8::from(input.up || input.jump_held));
        self.target = input.target.filter(|t| (t.0 - self.body.position.0).abs() > 0.3);
        if let Some(target) = self.target {
            self.facing_left = target.0 < self.body.position.0;
        } else if way != 0.0 {
            self.facing_left = way < 0.0;
        }
        let Some(ride) = &mut self.ride else { return };
        let drop = input.down && (input.jump || input.jump_held);
        ride.order = Order { way, lift, walk: input.walk, jump: input.jump, jump_held: input.jump_held, drop, left: self.facing_left };
        ride.up -= STEP;
        ride.down = ride.down.map(|t| t - STEP);
        let (up, down) = (ride.up > 0.0, ride.down);
        if down.is_some_and(|t| t <= 0.0) {
            self.ride = None;
        }
        // Les chocs ne le désarçonnent pas ; on ne pose pas de piège à cheval.
        self.push = (0.0, 0.0);
        input.attack &= self.gear.places.is_none();
        (self.on_ground, self.was_on_ground, self.last_ground, self.wall, self.swimming) = (true, true, self.time, 0.0, false);
        let pose = if up { "riding-mount" } else if down.is_some() { "riding-dismount" } else { "riding" };
        if let Some(pose) = self.hero.animation(pose) {
            self.animation.transition_to(pose, 0.1);
        }
        self.pace = 1.0;
        self.upper_body(solids, input);
    }

    /// Un pas de 1/60 s.
    pub fn update(&mut self, solids: &[Solid], input: Input) {
        self.time += STEP;
        if self.guise.is_some() {
            let input = if self.fighter.alive() { input } else { Input::default() };
            return self.prowl(solids, input);
        }
        // Mort, il ne répond plus ; en garde ou en frappant, il marche.
        let mut input = if self.fighter.alive() { input } else { Input::default() };
        if let Some(time) = self.rising {
            return self.ascend(time);
        }
        if self.titan.is_some() {
            return self.tread(solids, input);
        }
        if self.ride.is_some() && self.fighter.alive() {
            return self.canter(solids, input);
        }
        self.ride = None;
        self.pose = self.pose.map(|(name, left)| (name, left - STEP)).filter(|p| p.1 > 0.0);
        if self.pose.is_some() {
            input = Input::default();
        }
        // L'alacrité laisse courir en frappant.
        input.walk |= self.fighter.busy() && !self.fighter.under(Potion::Dexterity);
        input.walk |= self.fighter.snared();
        let duration = self.hero.animation(PLACE).map_or(0.0, |i| self.hero.moves().anims[i].duration()) + 0.1;
        self.placing = self.placing.map(|(t, done)| (t + STEP, done)).filter(|(t, _)| *t < duration && !self.fighter.shaken());
        if self.placing.is_some() {
            // StationaryUse : il ne bouge ni ne se tourne.
            input = Input { target: None, ..Input::default() };
        }
        // Pendant un lancer, Haut et Bas visent.
        let tilt = (input.up, input.down);
        self.target = input.target.filter(|t| (t.0 - self.body.position.0).abs() > 0.3);
        if let Some(target) = self.target.filter(|_| self.wall == 0.0) {
            self.facing_left = target.0 < self.body.position.0;
        }
        if self.fighter.aiming().is_some() && input.target.is_none() {
            (input.up, input.down) = (false, false);
        }
        self.roll(input);
        if !self.swim(input) {
            self.movement(solids, input);
        }
        let mut push = std::mem::take(&mut self.push);
        if push.0 * self.body.velocity.0 > 0.0 && self.body.velocity.0.abs() > FLUNG {
            // Déjà projeté : les chocs suivants du même coup ne s'ajoutent pas sans fin.
            push.0 = 0.0;
        }
        self.body.force = (self.body.force.0 + push.0, self.body.force.1 + push.1);
        self.last_velocity_x = self.body.velocity.0;
        let falling = self.body.velocity.1;
        let touches = self.body.step(solids, STEP);

        // Plafond : contact venu du dessus, ou sur le côté de la tête.
        let head = self.body.position.1 - self.size.1 / 4.0;
        self.under_ceiling = touches.iter().any(|t| t.normal.1 > 0.5 && t.point.1 < self.body.position.1)
            || (touches.iter().any(|t| t.normal.0.abs() > 0.3 && t.point.1 < head) && self.body.head_blocked(solids, self.size.0));

        // Mur : contact franc sur le côté, à mi-corps, avec un solide escaladable.
        self.against = [false; 2];
        let center = self.body.position.1;
        let at_side = |t: &Touch| t.normal.0.abs() > 0.85 && (t.point.1 - center).abs() < self.size.1 * 0.4;
        // Arrivé en haut d'une échelle, les pieds au-dessus d'une plateforme : on s'y pose au lieu
        // de rester accroché. Bas permet de reprendre l'échelle.
        let (x, feet) = (self.body.position.0, center + self.size.1 / 2.0);
        let landing = !input.down && solids.iter().any(|s| s.kind == Kind::TopOnly && s.shape.crossed((x, feet - 0.1), (x, feet + 1.0)));
        if landing && touches.iter().filter(|t| at_side(t)).all(|t| center < solids[t.solid].shape.top()) {
            self.wall = 0.0;
        }
        for t in &touches {
            let side = -t.normal.0;
            let pushing = (side > 0.0 && (input.right || self.wall > 0.0)) || (side < 0.0 && (input.left || self.wall < 0.0));
            if !at_side(t) {
                continue;
            }
            if pushing && solids[t.solid].climbable && !(landing && center < solids[t.solid].shape.top()) && self.next_jump < self.time && !self.jumping_down {
                self.wall = side.signum();
                self.wall_until = self.time + 0.1;
                self.last_ground = self.time;
            } else if !solids[t.solid].climbable || landing {
                self.against[usize::from(side > 0.0)] = true;
            }
        }

        let direction = if self.facing_left { -1.0 } else { 1.0 };
        // Sol : normale vers le haut. Parmi plusieurs, celle qui monte dans le sens de marche.
        let ground = touches
            .iter()
            .filter(|t| t.normal.1 < -0.05 && t.normal.0.abs() < 0.95 && !at_side(t))
            .map(|t| ((-t.normal.1, t.normal.0), t.solid))
            .min_by(|a, b| (a.0 .1 * direction).total_cmp(&(b.0 .1 * direction)));
        self.on_ground = ground.is_some() && self.body.velocity.1 > -20.0;
        if let Some((tangent, solid)) = ground.filter(|_| self.on_ground) {
            self.tangent = tangent;
            if self.time - self.last_ground > 0.1 && !self.swimming {
                self.fighter.land(falling, solids[solid].surface);
            }
            self.last_ground = self.time;
            self.body.intent.on_top_only = solids[solid].kind == Kind::TopOnly;
        }

        let speed = self.body.velocity.0.abs();
        let wanted = if self.swimming {
            FALL
        } else if self.wall != 0.0 && !self.on_ground {
            if self.body.velocity.1.abs() > 0.5 { CLIMBING } else { CLIMB_IDLE }
        } else if self.body.crouched {
            if speed > 0.5 { CROUCH_WALK } else { CROUCH_IDLE }
        } else if self.time - self.last_ground > 0.15 {
            if self.body.velocity.1 < 0.0 { RISE } else { FALL }
        } else if speed > 8.0 {
            RUN
        } else if speed > 0.5 {
            WALK
        } else {
            STAND
        };
        let back = self.target.is_some() && speed > 0.5 && (self.body.velocity.0 < 0.0) != self.facing_left;
        // Avec une arme : « idle », « walk-spear »... quand ces animations existent.
        let moves = self.hero.moves();
        let style = self.gear.style.as_str();
        let named = match wanted {
            WALK if back => self.hero.animation("walkback"),
            RUN if back => moves.styled("runback", if self.gear.arms.hands { "hands" } else { style }),
            RISE if back => self.hero.animation("jumpback-up"),
            FALL if back => self.hero.animation("jumpback-down"),
            STAND if !self.gear.arms.hands => self.gear.idle(self.hero.moves()),
            WALK if !self.gear.arms.hands => self.hero.moves().styled("walk", &self.gear.style),
            RUN if !self.gear.arms.hands => self.hero.moves().styled("run", &self.gear.style),
            RISE if !self.gear.arms.hands => self.hero.moves().styled("jump-up", &self.gear.style),
            FALL if !self.gear.arms.hands => self.hero.moves().styled("jump-down", &self.gear.style),
            _ => None,
        };
        let mut next = named.unwrap_or(wanted);
        // Cadence des pas selon la vitesse, et foulée de sprint (Human.cs).
        self.pace = 1.0;
        if wanted == WALK {
            self.pace = speed / MAX_WALK;
        } else if wanted == CROUCH_WALK {
            self.pace = speed / MAX_CROUCH;
        } else if wanted == RUN {
            self.pace = speed / MAX_RUN;
            if let Some(sprint) = self.hero.animation("sprint").filter(|_| !back) {
                let threshold = if self.animation.target() == sprint { 1.25 } else { 2.0 };
                if self.pace > threshold {
                    self.pace -= 1.0;
                    next = sprint;
                }
            }
        }
        if self.swimming {
            let (x, y) = self.body.velocity;
            let fast = x.hypot(y) > 5.0;
            self.pace = if fast { x.hypot(y) / water::MAX_SWIM } else { 1.0 };
            let stroke = if !fast { "swimming-idle" } else if x.abs() > 1.0 && (x < 0.0) != self.facing_left { "swimming-back" } else { "swimming-forward" };
            next = self.hero.animation(stroke).unwrap_or(next);
        }
        if let Some(t) = self.tumble {
            let back = t.way.0 != 0.0 && (t.way.0 < 0.0) != self.facing_left;
            let pose = match (t.wet, back) {
                (true, false) => self.hero.animation("flying-dash"),
                (true, true) => self.hero.animation("flying-dashback"),
                (false, _) => self.hero.moves().styled(if back { "rollback" } else { "roll" }, style),
            };
            (next, self.pace) = (pose.unwrap_or(next), 1.0);
        }
        if let Some(fall) = self.fighter.choose_fall(self.body.position, self.facing_left, solids).and_then(|fall| self.hero.animation(fall)) {
            (next, self.pace) = (fall, 1.0);
        }
        if let Some(place) = self.hero.animation(PLACE).filter(|_| self.placing.is_some()) {
            (next, self.pace) = (place, 1.0);
        }
        if let Some(pose) = self.pose.and_then(|(name, _)| self.hero.animation(name)).filter(|_| self.on_ground || self.pose.is_some_and(|p| p.0 == "divine_rise_end")) {
            (next, self.pace) = (pose, 1.0);
        }
        self.animation.transition_to(next, 0.1);
        (input.up, input.down) = tilt;
        self.upper_body(solids, input);
    }

    /// DivineRise : il quitte le sol et traverse tout, sans pesanteur.
    fn ascend(&mut self, time: f32) {
        self.rising = Some(time + STEP);
        self.body.force = (0.0, -self.body.weight() - if time > 0.5 { LIFT } else { 0.0 });
        self.body.step(&[], STEP);
        let slow = 1.0 / (1.0 + STEP * 4.0);
        self.body.velocity = (self.body.velocity.0 * slow, self.body.velocity.1 * slow);
        (self.on_ground, self.wall) = (false, 0.0);
        let start = self.hero.moves().duration("divine_rise") + 0.1;
        if let Some(next) = self.hero.animation(if time < start { "divine_rise" } else { "divine_inair" }) {
            self.animation.transition_to(next, 0.1);
        }
        self.pace = 1.0;
        self.upper_body(&[], Input::default());
    }

    pub fn length(&self, name: &str) -> f32 {
        self.moves().duration(name)
    }

    /// Un rocher ou une jarre se porte à bout de bras.
    pub fn carry(&mut self) {
        self.fighter.carries = self.hero.animation("torso-carry-pot").filter(|_| self.gear.carried);
    }

    /// SetCustomAnimation.
    pub fn strike_pose(&mut self, name: &'static str) {
        self.pose = Some((name, self.moves().duration(name)));
    }

    fn upper_body(&mut self, solids: &[Solid], input: Input) {
        // On ne frappe pas en roulant ; le coup demandé part à la fin.
        let tumbling = self.tumble.is_some();
        let asked = (input.attack && !self.attack_held) || std::mem::take(&mut self.eager);
        self.eager = asked && tumbling;
        let pressed = asked && !tumbling;
        let places = self.gear.places.is_some();
        if pressed && places && self.held.is_some() && self.on_ground && !self.fighter.busy() && !self.fighter.shaken() && self.placing.is_none() {
            self.placing = Some((0.0, false));
        }
        self.using = pressed && self.gear.tool;
        // Angle du regard, depuis les épaules.
        let eyes = self.focus.filter(|_| self.titan.is_some());
        let look = self.target.or(eyes).map(|(x, y)| (self.body.position.1 - self.size.1 * 0.2 - y).atan2((x - self.body.position.0).abs()));
        // Ce qui ne sait que se lancer (ForceThrow) compte aussi : poussière d'os, disque, foudre.
        let ranged = self.gear.arms.ranged || self.gear.missile.as_ref().is_some_and(|(a, _)| a.forced && a.trap.is_none() && !self.gear.tool);
        let wants = Wants {
            // Un arc ou une bombe ne frappent pas : attaquer, c'est tirer.
            attack: pressed && !ranged && !self.gear.tool && !places,
            throw: ((input.throw && !tumbling) || (pressed && ranged)) && self.held.is_some(),
            hold: input.hold,
            aim: look,
            look: look.filter(|_| self.wall == 0.0 && !tumbling),
            shield: input.shield && !tumbling,
            up: if self.target.is_some() { input.swipe < -1.0 } else { input.up || (eyes.is_some() && input.swipe < -1.0) },
            down: if self.target.is_some() { input.swipe > 1.0 } else { input.down || (eyes.is_some() && input.swipe > 1.0) },
            climbing: self.wall != 0.0,
        };
        self.attack_held = input.attack;
        let guarded = self.gear.guard.is_some_and(|g| g.strength > 0.0);
        self.fighter.burn(self.traits(), self.facing_left, true);
        self.fighter.act(wants, &self.gear.arms, self.gear.moveset(), guarded, &self.animation);
        self.stance = self.fighter.advance(&mut self.animation, self.pace, &self.gear.arms);
        let (x, feet) = (self.body.position.0, self.body.position.1 + self.size.1 / 2.0);
        self.fighter.tread(|| underfoot(solids, x, feet));
        let limbs = self.limbs();
        self.set_down(&limbs);
        if let Some(charge) = self.fighter.loosed.take() {
            self.loose(&limbs, charge);
        }
        self.fighter.aim(&limbs, &self.gear.arms, self.body.position, solids);
        if self.fighter.hits_wall(&self.gear.arms, solids) {
            self.wear += 0.5;
        }
    }

    /// À l'image UseFrame du geste, le piège quitte la main et tombe.
    fn set_down(&mut self, limbs: &[Limb]) {
        let (Some((time, false)), Some(frame)) = (self.placing, self.gear.places) else { return };
        let shown = &self.stance.main;
        let current = self.hero.animation(PLACE).is_some_and(|i| std::ptr::eq(&self.hero.moves().anims[i], shown.anim));
        let Some((ammo, image)) = self.gear.missile.clone().filter(|_| current && shown.k >= frame) else { return };
        self.placing = Some((time, true));
        self.outbox.push(Launch {
            owner: Owner::Player,
            ammo,
            image,
            color: self.hero.color(),
            from: self.hand(limbs),
            center: self.body.position,
            velocity: self.body.velocity,
            ware: self.held.clone(),
        });
        self.spent = true;
    }

    /// D'où et à quelle vitesse partirait un trait.
    fn throw_from(&self, limbs: &[Limb], charge: f32, spread: f32) -> Option<(Vec2, Vec2)> {
        let (ammo, _) = self.gear.missile.as_ref()?;
        let from = self.hand(limbs);
        // À la souris, le trait part droit sur le viseur ; trop près, l'angle du bras suffit.
        let straight = self.target.filter(|t| (t.0 - from.0).hypot(t.1 - from.1) > 4.0 && (t.0 < from.0) == self.facing_left);
        let angle = straight.map_or(self.fighter.angle(), |t| (from.1 - t.1).atan2((t.0 - from.0).abs()));
        let (s, c) = (angle + spread).sin_cos();
        let way = if self.facing_left { -1.0 } else { 1.0 };
        let v = self.body.velocity;
        Some((from, (v.0 + way * c * ammo.speed * charge, v.1 - s * ammo.speed * charge)))
    }

    fn loose(&mut self, limbs: &[Limb], charge: f32) {
        let Some((ammo, image)) = self.gear.missile.clone() else { return };
        for i in 0..ammo.number.max(1) {
            // Les flèches multiples partent en éventail (HydraSpread).
            let spread = (i as f32 - (ammo.number.max(1) - 1) as f32 / 2.0) * 0.1;
            let Some((from, velocity)) = self.throw_from(limbs, charge, spread) else { continue };
            self.outbox.push(Launch {
                owner: Owner::Player,
                ammo: ammo.clone(),
                image,
                color: self.hero.color(),
                from,
                center: self.body.position,
                velocity,
                ware: self.held.clone().filter(|_| i == 0 && !ammo.keeps),
            });
        }
        self.spent = !ammo.keeps;
    }

    /// Traits lâchés depuis la dernière lecture.
    pub fn launches(&mut self) -> Vec<Launch> {
        std::mem::take(&mut self.outbox)
    }

    /// Trajet prévu, tant que le lancer se prépare (pixels).
    pub fn trajectory(&self, solids: &[Solid]) -> Vec<(f32, f32)> {
        let Some((ammo, _)) = self.gear.missile.as_ref().filter(|_| self.fighter.aiming().is_some() && self.target.is_none()) else { return vec![] };
        let Some((from, velocity)) = self.throw_from(&self.limbs(), self.fighter.charge.max(0.75), 0.0) else { return vec![] };
        ammo.path(from, velocity, solids).into_iter().map(|(x, y)| (x * UNIT, y * UNIT)).collect()
    }

    /// Direction du regard : le viseur, ou droit devant.
    pub fn sight(&self) -> Vec2 {
        let p = self.body.position;
        let ahead = if self.facing_left { (-1.0, 0.0) } else { (1.0, 0.0) };
        self.target.map(|t| (t.0 - p.0, t.1 - p.1)).filter(|d| d.0.hypot(d.1) > 1.0).map_or(ahead, |d| (d.0 / d.0.hypot(d.1), d.1 / d.0.hypot(d.1)))
    }

    /// Un trait adverse, de `from` à `to`, avant la fraction `limit` du trajet.
    pub fn shot(&mut self, from: Vec2, to: Vec2, limit: f32, harm: f32, ammo: &Ammo) -> Option<(f32, Outcome)> {
        if !self.fighter.alive() {
            return None;
        }
        let limbs = self.limbs();
        let (t, limb) = combat::pierced(&limbs, from, to).filter(|(t, _)| *t <= limit)?;
        let blow = ammo.blow(harm, from, to, t, limb.name == "head");
        let (center, facing_left) = (self.body.position, self.facing_left);
        let (traits, fighter, guard) = self.target();
        Some((t, combat::land(Target { id: 0, fighter, guard, traits, limbs: &limbs, center, facing_left, player: true }, &blow)))
    }

    pub fn blast(&mut self, blast: Explosion, at: Vec2, solids: &[Solid], direct: bool) {
        let (center, facing_left) = (self.body.position, self.facing_left);
        let Some((blow, force)) = combat::blown(blast, at, center, solids, direct).filter(|_| self.fighter.alive()) else { return };
        let (traits, fighter, _) = self.target();
        combat::land(Target { id: 0, fighter, guard: None, traits, limbs: &[], center, facing_left, player: true }, &blow);
        self.push = (self.push.0 + force.0, self.push.1 + force.1);
    }

    /// Debout sur le sol à moins de `range` : de quoi allumer une mine.
    pub fn near(&self, at: Vec2, range: f32) -> bool {
        let p = self.body.position;
        self.fighter.alive() && self.on_ground && (p.0 - at.0).hypot(p.1 - at.1) < range
    }

    /// Des mâchoires de demi-largeur `half` se ferment sur lui ; son centre si elles l'ont pris.
    pub fn snap(&mut self, at: Vec2, half: f32, blow: &Blow) -> Option<Vec2> {
        let (center, facing_left) = (self.body.position, self.facing_left);
        if !self.fighter.alive() || !combat::treads(center, self.size, at, half) {
            return None;
        }
        let (traits, fighter, _) = self.target();
        fighter.snare(SNARE_TIME);
        combat::land(Target { id: 0, fighter, guard: None, traits, limbs: &[], center, facing_left, player: true }, blow);
        Some(center)
    }

    /// Une pique ou une lame le touche-t-elle ? `leap` : vitesse à laquelle elle le projette.
    pub fn mauled(&mut self, zone: &Polygon, from: Vec2, reach: f32, blow: impl Fn(Vec2, Vec2) -> Blow, leap: Option<Vec2>) -> bool {
        let (center, facing_left) = (self.body.position, self.facing_left);
        let near = (center.0 - from.0).hypot(center.1 - from.1) < reach + self.size.1;
        if !self.fighter.alive() || !near {
            return false;
        }
        let limbs = self.limbs();
        // Les piques arrêtent le corps ; une lame passe entre les membres.
        let body = Polygon::rectangle(center, (self.size.0 * 0.6, self.size.1), 0.0).filter(|b| leap.is_some() && b.overlaps(zone)).map(|_| (center, false));
        let Some((at, head)) = body.or_else(|| combat::grazed(&limbs, zone, from).filter(|_| leap.is_none())) else { return false };
        let (traits, fighter, guard) = self.target();
        let blow = Blow { head, ..blow(at, center) };
        combat::land(Target { id: 0, fighter, guard, traits, limbs: &limbs, center, facing_left, player: true }, &blow);
        if let Some((x, y)) = leap {
            // La vitesse est remplacée dans le sens des piques, gardée le long d'elles.
            self.body.velocity = (if x.abs() > 1.0 { x } else { self.body.velocity.0 }, if y.abs() > 1.0 { y } else { self.body.velocity.1 });
            self.on_ground = false;
        }
        true
    }

    /// Il est en train de poser un piège.
    pub fn placing(&self) -> bool {
        self.placing.is_some()
    }

    /// Où brûle ce qu'il tient allumé, et son effet.
    /// La flamme de la torche qu'il porte, et la portée de sa lumière.
    pub fn lamp(&self) -> Option<(Vec2, f32)> {
        let range = self.gear.lamp.filter(|_| self.guise.is_none() && self.fighter.alive() && !self.swimming)?;
        let limb = self.limbs().into_iter().find(|l| l.name == "shield")?;
        let (s, c) = limb.rotation.sin_cos();
        let up = 50.0 / UNIT;
        Some(((limb.center.0 + s * up, limb.center.1 - c * up), range))
    }

    pub fn torch(&self) -> Option<Vec2> {
        let lit = self.held.is_some() && self.fighter.alive() && self.gear.missile.as_ref().is_some_and(|(a, _)| a.lit_in_hand);
        lit.then(|| self.hand(&self.limbs()))
    }

    fn hand(&self, limbs: &[Limb]) -> Vec2 {
        limbs.iter().find(|l| l.name == "weapon").map_or(self.body.position, |l| l.center)
    }

    pub fn limbs(&self) -> Vec<Limb<'a>> {
        if let Some(g) = &self.guise {
            return actors::limbs(self.hero.assets_of(g.npc), &g.npc.look, &self.stance, self.body.position, self.facing_left);
        }
        if let Some(t) = &self.titan {
            return actors::limbs(self.hero.assets_of(t.npc), &t.look, &self.stance, self.body.position, self.facing_left);
        }
        self.hero.limbs(&self.stance, self.body.position, self.facing_left)
    }

    /// Ce qu'il faut pour lui porter un coup.
    pub fn target(&mut self) -> (&Traits, &mut Fighter<'a>, Option<&mut Guard>) {
        (self.traits(), &mut self.fighter, self.gear.guard.as_mut())
    }

    pub fn team(&self) -> i32 {
        self.hero.traits().team
    }

    /// Debout sur quelque chose.
    pub fn grounded(&self) -> bool {
        self.on_ground
    }

    pub fn facing_left(&self) -> bool {
        self.facing_left
    }

    pub fn speed(&self) -> f32 {
        self.body.velocity.0.hypot(self.body.velocity.1)
    }

    /// Le joueur dans sa pose du dernier pas.
    pub fn draw(&self) -> Vec<Fixed> {
        if let Some(g) = &self.guise {
            return actors::draw(self.hero.assets_of(g.npc), &g.npc.look, &Equipment::default(), &self.stance, self.position(), self.facing_left, 1.0);
        }
        if let Some(t) = &self.titan {
            // Il grandit les pieds au sol.
            let (x, y) = self.position();
            let at = (x, y + self.size.1 * (1.0 - t.grown) / 2.0 * UNIT);
            return actors::draw(self.hero.assets_of(t.npc), &t.look, &self.gear, &self.stance, at, self.facing_left, 1.0);
        }
        let mut gear = self.gear.clone();
        if self.fighter.empty_handed() || self.placing.is_some_and(|(_, done)| done) {
            gear.weapon = None;
        }
        self.hero.draw(&gear, &self.stance, self.position(), self.facing_left)
    }

    /// Contour du corps physique.
    pub fn outline(&self, image: usize) -> Vec<Fixed> {
        let (rx, ry, dy) = if self.body.crouched {
            (self.size.0 / 2.0, self.size.1 / 3.0, self.size.1 / 6.0)
        } else {
            (self.size.0 / 2.0, self.size.1 / 2.0, 0.0)
        };
        let ellipse = Outline::ellipse(rx, ry).map(|(x, y)| (x, y + dy));
        Outline::new(ellipse, self.position(), 0.0, [1.0; 4]).outline(image, 3.0).collect()
    }
}
