//! Le joueur en mouvement : CFunc.Movement (course, marche, saut) sur la physique portée.
use crate::actors::{Fixed, Hero, Outline};
use crate::equipment::Equipment;
use crate::scene::Frame;
use crate::level::UNIT;
use crate::physics::{Body, Intent, Kind, Solid, STEP};
use crate::player::{Overlay, Player};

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
    /// Le coup se prépare tant que la touche est tenue et part au relâchement.
    pub attack: bool,
}

/// Haut du corps : animation superposée et étape du coup.
#[derive(Default)]
struct Upper<'a> {
    overlay: Option<Overlay<'a>>,
    charging: bool,
    strike_until: f32,
}

pub struct Play<'a> {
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
    jumping_down: bool,
    drop_until: f32,
    next_jump: f32,
    last_velocity_x: f32,
    /// Accroupissement imposé par un plafond.
    forced_until: f32,
    under_ceiling: bool,
    /// PlaySpeedMultiplier de l'animation des jambes.
    pace: f32,
    upper: Upper<'a>,
    /// Suffixe d'animation de l'arme tenue, et ce que le joueur porte.
    pub style: String,
    pub armed: bool,
    pub shielded: bool,
}

impl<'a> Play<'a> {
    pub fn new(hero: &'a Hero) -> Option<Self> {
        let s = &hero.spawn;
        let position = (s.position.0 / UNIT, s.position.1 / UNIT);
        // Densité du corps : Class.Density (0,5) / 2.
        let body = Body::character(position, s.size.0, s.size.1, 0.25)?;
        Some(Play {
            hero,
            body,
            animation: Player::new(&hero.anims, STAND),
            size: s.size,
            facing_left: s.facing_left,
            time: 0.0,
            on_ground: false,
            was_on_ground: false,
            tangent: (1.0, 0.0),
            last_ground: f32::MIN,
            wall: 0.0,
            wall_until: 0.0,
            jumping_down: false,
            drop_until: 0.0,
            next_jump: 0.0,
            last_velocity_x: 0.0,
            forced_until: 0.0,
            under_ceiling: false,
            pace: 1.0,
            upper: Upper::default(),
            style: String::new(),
            armed: false,
            shielded: false,
        })
    }

    /// Position en pixels.
    pub fn position(&self) -> (f32, f32) {
        (self.body.position.0 * UNIT, self.body.position.1 * UNIT)
    }

    pub fn on_ground(&self) -> bool {
        self.on_ground
    }

    pub fn on_wall(&self) -> bool {
        self.wall != 0.0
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
        let crouching = self.on_ground && (input.down || forced);
        let v = self.body.velocity;
        let mut force = (0.0_f32, 0.0_f32);
        for (held, dir) in [(input.left, -1.0_f32), (input.right, 1.0)] {
            if !held {
                continue;
            }
            self.facing_left = dir < 0.0;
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
        // AllowJump reste vrai 0,2 s après avoir quitté le sol ou le mur.
        if input.jump && !forced && !self.jumping_down && self.time - self.last_ground <= 0.2 && self.next_jump < self.time {
            self.body.velocity.1 = 0.0;
            force.1 = -FORCE * JUMP;
            if self.wall != 0.0 {
                force.0 = 0.0;
                self.wall = 0.0;
            }
            self.next_jump = self.time + 0.3;
            self.on_ground = false;
            self.was_on_ground = false;
            self.last_ground = f32::MIN;
        }
        if self.on_ground && self.wall == 0.0 {
            // La force suit la pente.
            let size = force.0.hypot(force.1) * if force.0 > 0.0 { 1.0 } else { -1.0 };
            force = (size * self.tangent.0, size * self.tangent.1);
            if force.1 < 0.0 {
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

    /// Un pas de 1/60 s.
    pub fn update(&mut self, solids: &[Solid], input: Input) {
        self.time += STEP;
        self.movement(solids, input);
        self.last_velocity_x = self.body.velocity.0;
        let touches = self.body.step(solids, STEP);

        // Plafond : contact venu du dessus, ou sur le côté de la tête.
        let head = self.body.position.1 - self.size.1 / 4.0;
        self.under_ceiling = touches.iter().any(|t| t.normal.1 > 0.5 && t.point.1 < self.body.position.1)
            || (touches.iter().any(|t| t.normal.0.abs() > 0.3 && t.point.1 < head) && self.body.head_blocked(solids, self.size.0));

        // Mur : contact franc sur le côté, à mi-corps, avec un solide escaladable.
        for t in &touches {
            let side = -t.normal.0;
            let level = (t.point.1 - self.body.position.1).abs() < self.size.1 * 0.4;
            let pushing = (side > 0.0 && (input.right || self.wall > 0.0)) || (side < 0.0 && (input.left || self.wall < 0.0));
            if side.abs() > 0.85 && level && pushing && solids[t.solid].climbable && self.next_jump < self.time && !self.jumping_down {
                self.wall = side.signum();
                self.wall_until = self.time + 0.1;
                self.last_ground = self.time;
            }
        }

        let direction = if self.facing_left { -1.0 } else { 1.0 };
        // Sol : normale vers le haut. Parmi plusieurs, celle qui monte dans le sens de marche.
        let ground = touches
            .iter()
            .filter(|t| t.normal.1 < -0.05 && t.normal.0.abs() < 0.95)
            .map(|t| ((-t.normal.1, t.normal.0), t.solid))
            .min_by(|a, b| (a.0 .1 * direction).total_cmp(&(b.0 .1 * direction)));
        self.on_ground = ground.is_some() && self.body.velocity.1 > -20.0;
        if let Some((tangent, solid)) = ground.filter(|_| self.on_ground) {
            self.tangent = tangent;
            self.last_ground = self.time;
            self.body.intent.on_top_only = solids[solid].kind == Kind::TopOnly;
        }

        let speed = self.body.velocity.0.abs();
        let wanted = if self.wall != 0.0 && !self.on_ground {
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
        // Avec une arme : « idle », « walk-spear »... quand ces animations existent.
        let named = match wanted {
            STAND if self.armed => self.named("idle"),
            WALK if self.armed => self.named("walk"),
            RUN if self.armed => self.named("run"),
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
            if let Some(sprint) = self.hero.animation("sprint") {
                let threshold = if self.animation.target() == sprint { 1.25 } else { 2.0 };
                if self.pace > threshold {
                    self.pace -= 1.0;
                    next = sprint;
                }
            }
        }
        self.animation.transition_to(next, 0.1);
        self.upper_body(input);
    }

    /// L'animation `base-<style>` si elle existe, sinon `base`.
    fn named(&self, base: &str) -> Option<usize> {
        let styled = (!self.style.is_empty()).then(|| self.hero.animation(&format!("{base}-{}", self.style))).flatten();
        styled.or_else(|| self.hero.animation(base))
    }

    fn upper_body(&mut self, input: Input) {
        let free = self.wall == 0.0;
        let attacking = input.attack && self.armed && free;
        let released = !attacking && self.upper.charging;
        self.upper.charging = attacking;
        let wanted = if attacking {
            self.named("torso-meleethrust-charge")
        } else if released {
            let strike = self.named("torso-meleethrust-release");
            self.upper.strike_until = self.time + strike.map_or(0.0, |i| self.hero.anims[i].duration().max(0.2));
            strike
        } else if self.upper.strike_until > self.time {
            return;
        } else if input.shield && self.shielded && free {
            self.hero.animation("torso-shield-block")
        } else {
            None
        };
        match (wanted, &mut self.upper.overlay) {
            (Some(target), Some(o)) => o.request(target, 0.1),
            (Some(target), None) => self.upper.overlay = Some(Overlay::new(&self.animation, target, 0.1)),
            // HumanAnimationRemoveBlended : retour en 0,5 s.
            (None, Some(o)) => o.release(0.5),
            (None, None) => {}
        }
    }

    /// Avance l'animation de dt secondes et renvoie le dessin du joueur.
    pub fn draw(&mut self, dt: f32, gear: &Equipment) -> Vec<Fixed> {
        let (animation, k, local) = self.animation.update_at(dt, self.pace);
        let blend = self.upper.overlay.as_mut().and_then(|o| o.update(dt, (animation, k, &local)));
        if blend.is_none() {
            self.upper.overlay = None;
        }
        let main = Frame { anim: animation, k, poses: animation.world(k, &local) };
        let blend = blend.map(|(anim, k, local)| Frame { anim, k, poses: anim.world(k, &local) });
        self.hero.draw(gear, &main, blend.as_ref(), self.position(), self.facing_left)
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
