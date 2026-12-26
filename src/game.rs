//! Le joueur en mouvement : CFunc.Movement (course, marche, saut) sur la physique portée.
use crate::actors::{Fixed, Hero, Outline};
use crate::level::UNIT;
use crate::physics::{Body, Intent, Kind, Solid, STEP};
use crate::player::Player;

// Valeurs par défaut de CharacterClass, que Player.xml ne change pas.
const FORCE: f32 = 4465.0;
const AIR: f32 = 0.5;
const DOWN: f32 = 0.5;
const JUMP: f32 = 5.5;
const TURN: f32 = 2.0;
const CLIMB: f32 = 2.5;
const MAX_RUN: f32 = 15.0;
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
        if input.jump && input.down {
            if !self.jumping_down && (self.on_ground || self.wall != 0.0) {
                self.drop_until = self.time + 0.25;
                self.on_ground = false;
                self.wall = 0.0;
            }
            self.jumping_down = true;
        } else if self.drop_until < self.time {
            self.jumping_down = false;
        }

        let crouching = self.on_ground && (input.down || (self.body.crouched && self.body.head_blocked(solids, self.size.0)));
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
        if input.jump && !self.jumping_down && self.time - self.last_ground <= 0.2 && self.next_jump < self.time {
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
        self.animation.transition_to(wanted, 0.1);
    }

    /// Avance l'animation de dt secondes et renvoie le dessin du joueur.
    pub fn draw(&mut self, dt: f32) -> Vec<Fixed> {
        let (animation, k, local) = self.animation.update(dt);
        let poses = animation.world(k, &local);
        self.hero.draw(animation, k, &poses, self.position(), self.facing_left)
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
