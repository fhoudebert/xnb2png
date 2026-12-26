//! Le joueur en mouvement : CFunc.Movement (course, marche, saut) sur la physique portée.
use crate::actors::{Fixed, Hero, Outline};
use crate::level::UNIT;
use crate::physics::{Body, Solid, STEP};
use crate::player::Player;

// Valeurs par défaut de CharacterClass, que Player.xml ne change pas.
const FORCE: f32 = 4465.0;
const AIR: f32 = 0.5;
const DOWN: f32 = 0.5;
const JUMP: f32 = 5.5;
const TURN: f32 = 2.0;
const MAX_RUN: f32 = 15.0;
const MAX_WALK: f32 = 7.0;
const MAX_AIR: f32 = 10.0;
const MAX_DOWN: f32 = 10.0;

/// Indices dans Hero::anims.
const STAND: usize = 0;
const WALK: usize = 1;
const RUN: usize = 2;
const RISE: usize = 3;
const FALL: usize = 4;

#[derive(Clone, Copy, Default)]
pub struct Input {
    pub left: bool,
    pub right: bool,
    pub walk: bool,
    /// Vrai au seul pas où la touche vient d'être enfoncée.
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

    fn movement(&mut self, input: Input) {
        if self.on_ground && !self.was_on_ground {
            self.body.velocity.0 = self.last_velocity_x;
        }
        self.was_on_ground = self.on_ground;
        let v = self.body.velocity;
        let mut force = (0.0_f32, 0.0_f32);
        for (held, dir) in [(input.left, -1.0_f32), (input.right, 1.0)] {
            if !held {
                continue;
            }
            self.facing_left = dir < 0.0;
            let along = v.0 * dir;
            let push = if !self.on_ground {
                if along < MAX_AIR { FORCE * AIR } else { 0.0 }
            } else if input.walk {
                (if along < -2.0 { FORCE } else { 0.0 }) + if along < MAX_WALK { FORCE } else { 0.0 }
            } else if along < -8.0 {
                FORCE * TURN
            } else if along < MAX_RUN {
                FORCE
            } else {
                0.0
            };
            force.0 += push * dir;
        }
        if !self.on_ground && v.1 < MAX_DOWN {
            force.1 += FORCE * DOWN;
        }
        // AllowJump reste vrai 0,2 s après avoir quitté le sol.
        if input.jump && self.time - self.last_ground <= 0.2 && self.next_jump < self.time {
            self.body.velocity.1 = 0.0;
            force.1 = -FORCE * JUMP;
            self.next_jump = self.time + 0.3;
            self.on_ground = false;
            self.was_on_ground = false;
            self.last_ground = f32::MIN;
        }
        if self.on_ground {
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
    }

    /// Un pas de 1/60 s.
    pub fn update(&mut self, solids: &[Solid], input: Input) {
        self.time += STEP;
        self.movement(input);
        self.last_velocity_x = self.body.velocity.0;
        let touches = self.body.step(solids, STEP);
        let direction = if self.facing_left { -1.0 } else { 1.0 };
        // Sol : normale vers le haut. Parmi plusieurs, celle qui monte dans le sens de marche.
        let ground = touches
            .iter()
            .filter(|t| t.normal.1 < -0.05 && t.normal.0.abs() < 0.95)
            .map(|t| (-t.normal.1, t.normal.0))
            .min_by(|a, b| (a.1 * direction).total_cmp(&(b.1 * direction)));
        self.on_ground = ground.is_some() && self.body.velocity.1 > -20.0;
        if let Some(tangent) = ground.filter(|_| self.on_ground) {
            self.tangent = tangent;
            self.last_ground = self.time;
        }

        let speed = self.body.velocity.0.abs();
        let wanted = if self.time - self.last_ground > 0.15 {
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
        let ellipse = Outline::ellipse(self.size.0 / 2.0, self.size.1 / 2.0);
        Outline::new(ellipse, self.position(), 0.0, [1.0; 4]).outline(image, 3.0).collect()
    }
}
