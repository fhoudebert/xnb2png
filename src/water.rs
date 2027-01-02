//! L'eau (BuoyancyController) : elle porte, freine, et parfois empoisonne.
use crate::physics::{Body, Vec2};

/// ForceMultiply_Water, Maxspeed_Water et coefficient de frottement de BuoyancyController.
pub const STROKE: f32 = 0.5;
pub const MAX_SWIM: f32 = 22.0;
const DRAG: f32 = 2.0;
/// InWaterPercent : au-delà, la pesanteur ne compte plus ; en deçà, on ne monte plus à la nage.
const AFLOAT: f32 = 0.4;
const SURFACE: f32 = 0.6;

/// Brosse isWater : centre et demi-tailles, en unités.
#[derive(Clone, Copy, Debug)]
pub struct Pool {
    pub id: i32,
    pub at: Vec2,
    pub half: Vec2,
    /// isPoison.
    pub poison: bool,
}

/// InWaterPercent d'un corps, et si l'eau est empoisonnée ; None au sec. L'eau ne compte qu'une fois au-dessus
/// de la taille, le poison dès les pieds.
pub fn depth(pools: &[Pool], at: Vec2, height: f32) -> Option<(f32, bool)> {
    let inside = |p: &&Pool| (at.0 - p.at.0).abs() < p.half.0 && at.1 + height / 2.0 > p.at.1 - p.half.1 && at.1 - height / 2.0 < p.at.1 + p.half.1;
    let pool = pools.iter().find(inside)?;
    Some((((at.1 - (pool.at.1 - pool.half.1)) / height).clamp(0.0, 1.0), pool.poison))
}

/// Un pas de nage : l'eau porte et freine ; `way` : vers où il pousse, de -1 à 1 ; `force` : BaseMovementForce.
pub fn swim(body: &mut Body, deep: f32, way: Vec2, force: f32, size: Vec2) {
    let v = body.velocity;
    let stroke = |way: f32, v: f32| way * force * STROKE * if way * v < 0.0 { 2.0 } else { 1.0 };
    let mut push = (stroke(way.0, v.0), stroke(way.1, v.1));
    if deep < SURFACE && push.1 < 0.0 {
        push.1 = 0.0;
    }
    if deep > AFLOAT {
        push.1 -= body.weight();
    }
    let area = std::f32::consts::FRAC_PI_4 * size.0 * size.1 * (deep + 0.5).min(1.0);
    body.force = (body.force.0 + push.0 - DRAG * area * v.0, body.force.1 + push.1 - DRAG * area * v.1);
    let speed = v.0.hypot(v.1);
    if speed > MAX_SWIM {
        body.velocity = (v.0 * MAX_SWIM / speed, v.1 * MAX_SWIM / speed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::STEP;

    #[test]
    fn il_flotte_et_nage() {
        let pools = [Pool { id: 0, at: (0.0, 50.0), half: (100.0, 50.0), poison: true }];
        let size = (3.5, 7.25);
        let mut body = Body::character((0.0, -10.0), size.0, size.1, 0.25).unwrap();
        let mut run = |way: Vec2, steps: usize| {
            for _ in 0..steps {
                if let Some((deep, poison)) = depth(&pools, body.position, size.1).filter(|d| d.0 > 0.0) {
                    assert!(poison);
                    swim(&mut body, deep, way, 4465.0, size);
                }
                body.step(&[], STEP);
            }
            body.position
        };
        let sunk = run((0.0, 0.0), 180);
        assert!((1.0..30.0).contains(&sunk.1), "{sunk:?}");
        // Vers la surface, il y reste ; puis il avance.
        let up = run((0.0, -1.0), 300);
        assert!((0.0..8.0).contains(&up.1), "{up:?}");
        let ahead = run((1.0, 0.0), 60);
        assert!((8.0..25.0).contains(&ahead.0), "{ahead:?}");
    }
}
