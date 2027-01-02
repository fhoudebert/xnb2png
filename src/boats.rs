//! Bateaux (BOAT) : ce qui flotte, tangue et avance (BoatUpdate d'OFunc.cs et BuoyancyController).
//!
//! Le jeu confie la coque à son moteur physique ; ici elle est découpée en tranches verticales, et l'on
//! additionne la poussée de celles qui trempent. Seul le fond l'arrête, pas les quais.
use crate::physics::{Vec2, GRAVITY, STEP};
use crate::water::Pool;

/// Density des bateaux, et celle de l'eau.
const DENSITY: f32 = 100.0;
const WATER: f32 = 0.2;
/// LinearDragCoefficient.
const DRAG: f32 = 2.0;
/// Le moteur physique laisse un bateau si lourd se balancer sans fin : on l'apaise un peu.
const CALM: f32 = 1.2;
/// BoatUpdate : angle au-delà duquel il ne penche plus.
const LEAN: f32 = 0.12;
const SLICES: usize = 32;

/// Coque relevée sur la texture « -collision », par rapport à son centre, proue à gauche : abscisse, pont et quille.
pub struct Model {
    name: &'static str,
    pub outline: &'static [(f32, f32, f32)],
    /// WaterMultiply.
    lift: f32,
    /// Centre de la coque par rapport à celui de toute l'image, gréement compris, en pixels.
    pub offset: Vec2,
}

const MODELS: [Model; 2] = [
    Model {
        name: "boat-seaship",
        outline: &[(-32.0, -1.0, 1.5), (-22.9, -3.25, 3.0), (-11.8, -3.2, 4.3), (1.1, -2.4, 4.7), (17.0, -3.2, 2.6), (26.6, -5.6, -1.2), (31.4, -8.0, -4.0)],
        lift: 1500.0,
        offset: (-41.0, 165.8),
    },
    Model {
        name: "fishingboat",
        outline: &[(-31.9, -9.8, -8.0), (-27.5, -8.2, 0.0), (-20.0, -5.4, 4.8), (-12.5, -2.7, 5.8), (4.0, -2.3, 5.8), (17.2, -5.2, 4.5), (31.5, -5.2, 2.0)],
        lift: 1200.0,
        offset: (5.0, 150.4),
    },
];

impl Model {
    pub fn of(classfile: &str) -> Option<&'static Model> {
        MODELS.iter().find(|m| classfile.ends_with(m.name))
    }

    /// Ses morceaux, chacun convexe ; `flipped` : proue à droite.
    pub fn parts(&self, flipped: bool) -> impl Iterator<Item = Vec<Vec2>> + '_ {
        let side = if flipped { -1.0 } else { 1.0 };
        self.outline.windows(2).map(move |w| {
            let (a, b) = (w[0], w[1]);
            vec![(side * a.0, a.1), (side * b.0, b.1), (side * b.0, b.2), (side * a.0, a.2)]
        })
    }
}

pub struct Boat {
    /// Son rang parmi les mobiles du niveau.
    pub rig: usize,
    /// Le navire du joueur (« seaship »).
    pub ship: bool,
    /// Vers où il prend le large : à l'opposé de sa proue (-1 : à gauche).
    pub side: f32,
    /// Tranches : abscisse, dessus, dessous.
    slices: Vec<(f32, f32, f32)>,
    width: f32,
    area: f32,
    /// Moment d'inertie, à densité 1.
    inertia: f32,
    buoyancy: f32,
    /// Tirant sous son centre.
    pub keel: f32,
    pub speed: Vec2,
    spin: f32,
    /// Force horizontale demandée pour ce pas.
    pub pull: f32,
}

impl Boat {
    pub fn new(model: &Model, flipped: bool, rig: usize) -> Boat {
        let (first, last) = (model.outline[0].0, model.outline[model.outline.len() - 1].0);
        let width = (last - first) / SLICES as f32;
        let slices: Vec<_> = (0..SLICES)
            .map(|i| {
                let x = first + (i as f32 + 0.5) * width;
                let at = model.outline.windows(2).find(|w| x <= w[1].0).unwrap_or(&model.outline[model.outline.len() - 2..]);
                let u = (x - at[0].0) / (at[1].0 - at[0].0);
                (if flipped { -x } else { x }, at[0].1 + (at[1].1 - at[0].1) * u, at[0].2 + (at[1].2 - at[0].2) * u)
            })
            .collect();
        let keel = slices.iter().map(|s| s.2).fold(0.0, f32::max);
        let area = slices.iter().map(|s| (s.2 - s.1) * width).sum();
        let inertia = slices.iter().map(|(x, a, b)| (b - a) * width * (x * x + ((a + b) / 2.0).powi(2) + (b - a).powi(2) / 12.0)).sum();
        Boat { rig, ship: model.name == "boat-seaship", side: if flipped { -1.0 } else { 1.0 }, slices, width, area, inertia, buoyancy: WATER * model.lift, keel, speed: (0.0, 0.0), spin: 0.0, pull: 0.0 }
    }

    /// Un pas : où il est désormais, et comment il penche. Loin de l'eau, il reste où il est. `bed` : hauteur du fond.
    pub fn step(&mut self, pools: &[Pool], at: Vec2, angle: f32, bed: Option<f32>) -> (Vec2, f32) {
        let pull = std::mem::take(&mut self.pull);
        let Some(pool) = pools.iter().find(|p| (at.0 - p.at.0).abs() < p.half.0 && at.1 < p.at.1 + p.half.1) else { return (at, angle) };
        let surface = pool.at.1 - pool.half.1;
        if at.1 < surface - 60.0 {
            return (at, angle);
        }
        let (s, c) = angle.sin_cos();
        let (mut wet, mut torque) = (0.0, 0.0);
        for (x, top, bottom) in &self.slices {
            // Peu penché : la tranche reste verticale.
            let (x, y) = (x * c, at.1 + x * s);
            let deep = ((y + bottom) - (y + top).max(surface)).max(0.0) * self.width;
            wet += deep;
            torque -= x * deep;
        }
        let mass = DENSITY * self.area;
        let drag = 1.0 / (1.0 + STEP * DRAG * wet / mass);
        let calm = 1.0 / (1.0 + STEP * CALM * if wet > 0.0 { 1.0 } else { 0.0 });
        self.speed.0 = (self.speed.0 + pull / mass * STEP) * drag;
        self.speed.1 = (self.speed.1 + (GRAVITY - self.buoyancy * wet * GRAVITY / mass) * STEP) * drag * calm;
        self.spin = (self.spin + torque * self.buoyancy * GRAVITY / (DENSITY * self.inertia) * STEP) * calm;
        let turned = angle + self.spin * STEP;
        if turned.abs() > LEAN {
            self.spin = 0.0;
        }
        let mut y = at.1 + self.speed.1 * STEP;
        if let Some(aground) = bed.map(|b| b - self.keel).filter(|b| *b < y) {
            // Il touche le fond, et s'y couche.
            (y, self.speed) = (aground, (self.speed.0 * 0.9, self.speed.1.min(0.0)));
        }
        ((at.0 + self.speed.0 * STEP, y), turned.clamp(-LEAN, LEAN))
    }

    /// Un souffle le pousse, d'un coup.
    pub fn shove(&mut self, impulse: Vec2, lean: f32) {
        let mass = DENSITY * self.area;
        self.spin += 0.15 * lean;
        self.speed = (self.speed.0 + impulse.0 / mass, self.speed.1 + impulse.1 / mass);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sail(steps: usize, pull: f32, tide: f32) -> (Vec2, f32) {
        let mut pool = Pool { id: 0, at: (0.0, 50.0), half: (900.0, 50.0), poison: false };
        let mut boat = Boat::new(Model::of("Boats\\boat-seaship").unwrap(), true, 0);
        let (mut at, mut angle) = ((0.0, -6.0), 0.0);
        for _ in 0..steps {
            pool.at.1 -= tide;
            boat.pull = pull;
            (at, angle) = boat.step(&[pool], at, angle, Some(at.1 + 90.0));
            assert!(angle.abs() <= LEAN);
        }
        (at, angle)
    }

    #[test]
    fn il_flotte_le_pont_au_sec() {
        let (at, angle) = sail(1200, 0.0, 0.0);
        // Le pont est 2,4 à 3,2 unités au-dessus du centre, la quille 4,7 en dessous.
        assert!((-3.5..1.5).contains(&at.1), "{at:?}");
        assert!(angle.abs() < 0.11 && at.0.abs() < 0.1, "{angle}");
    }

    #[test]
    fn il_s_echoue() {
        let pool = Pool { id: 0, at: (0.0, 50.0), half: (900.0, 50.0), poison: false };
        let mut boat = Boat::new(Model::of("Boats\\boat-seaship").unwrap(), true, 0);
        let (mut at, mut angle) = ((0.0, -20.0), 0.0);
        for _ in 0..600 {
            (at, angle) = boat.step(&[pool], at, angle, Some(1.0));
        }
        assert!((at.1 + boat.keel - 1.0).abs() < 0.01 && angle.abs() <= LEAN, "{at:?}");
    }

    #[test]
    fn la_maree_le_souleve_et_le_vent_le_pousse() {
        let still = sail(600, 0.0, 0.0).0;
        let (at, _) = sail(600, -500_000.0, 0.1);
        assert!((at.1 - still.1 + 60.0).abs() < 4.0, "{at:?} {still:?}");
        assert!(at.0 < -100.0, "{at:?}");
    }
}
