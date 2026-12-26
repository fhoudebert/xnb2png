//! Portage de la partie de Farseer (Apotheon.Physics) utile à un corps à rotation bloquée
//! sur un décor statique. Unités du monde, y vers le bas.

pub const GRAVITY: f32 = 110.0;
/// Start.TimeStep.
pub const STEP: f32 = 1.0 / 60.0;
const LINEAR_SLOP: f32 = 0.005;
const POLYGON_RADIUS: f32 = 0.01;
const VELOCITY_ITERATIONS: usize = 8;
const POSITION_ITERATIONS: usize = 3;
const BAUMGARTE: f32 = 0.2;
const MAX_CORRECTION: f32 = 0.2;
const MAX_TRANSLATION: f32 = 4.0;
/// Fixture.Friction par défaut.
const STATIC_FRICTION: f32 = 0.2;

pub type Vec2 = (f32, f32);

fn add(a: Vec2, b: Vec2) -> Vec2 {
    (a.0 + b.0, a.1 + b.1)
}
fn sub(a: Vec2, b: Vec2) -> Vec2 {
    (a.0 - b.0, a.1 - b.1)
}
fn mul(a: Vec2, s: f32) -> Vec2 {
    (a.0 * s, a.1 * s)
}
fn dot(a: Vec2, b: Vec2) -> f32 {
    a.0 * b.0 + a.1 * b.1
}

/// PolygonTools.CreateEllipse.
pub fn ellipse(rx: f32, ry: f32, edges: usize) -> Vec<Vec2> {
    let step = std::f32::consts::TAU / edges as f32;
    std::iter::once((rx, 0.0))
        .chain((1..edges).rev().map(|i| {
            let (s, c) = (step * i as f32).sin_cos();
            (rx * c, -ry * s)
        }))
        .collect()
}

/// PolygonTools.CreateRoundedRectangle.
pub fn rounded_rectangle(w: f32, h: f32, rx: f32, ry: f32, segments: i32) -> Vec<Vec2> {
    let count = segments * 4 + 8;
    let angle = std::f32::consts::TAU / (count - 4) as f32;
    let quarter = count / 4;
    let mut center = (w / 2.0 - rx, h / 2.0 - ry);
    let mut vertices = vec![add(center, (rx, 0.0))];
    let mut shift = 0;
    for i in 1..count {
        if i == quarter || i == quarter * 3 {
            center.0 = -center.0;
            shift -= 1;
        } else if i == quarter * 2 {
            center.1 = -center.1;
            shift -= 1;
        }
        let (s, c) = (angle * -(i + shift) as f32).sin_cos();
        vertices.push(add(center, (rx * c, -ry * s)));
    }
    vertices
}

#[derive(Clone)]
pub struct Polygon {
    vertices: Vec<Vec2>,
    normals: Vec<Vec2>,
    pub center: Vec2,
}

impl Polygon {
    /// Sommets d'un polygone convexe, dans un sens quelconque ; None s'il est dégénéré.
    pub fn new(mut vertices: Vec<Vec2>) -> Option<Self> {
        vertices.dedup_by(|a, b| dot(sub(*a, *b), sub(*a, *b)) < 1e-8);
        let n = vertices.len();
        if n < 3 {
            return None;
        }
        let area: f32 = (0..n).map(|i| vertices[i].0 * vertices[(i + 1) % n].1 - vertices[(i + 1) % n].0 * vertices[i].1).sum();
        if area.abs() < 1e-6 {
            return None;
        }
        if area < 0.0 {
            vertices.reverse();
        }
        let normals = (0..n)
            .map(|i| {
                let e = sub(vertices[(i + 1) % n], vertices[i]);
                let length = e.0.hypot(e.1).max(1e-9);
                (e.1 / length, -e.0 / length)
            })
            .collect();
        let center = mul(vertices.iter().fold((0.0, 0.0), |a, &v| add(a, v)), 1.0 / n as f32);
        Some(Polygon { vertices, normals, center })
    }

    pub fn area(&self) -> f32 {
        let n = self.vertices.len();
        0.5 * (0..n).map(|i| self.vertices[i].0 * self.vertices[(i + 1) % n].1 - self.vertices[(i + 1) % n].0 * self.vertices[i].1).sum::<f32>()
    }

    fn translated(&self, by: Vec2) -> Polygon {
        Polygon {
            vertices: self.vertices.iter().map(|&v| add(v, by)).collect(),
            normals: self.normals.clone(),
            center: add(self.center, by),
        }
    }

    /// Plus grande séparation de `other` par rapport à une face de ce polygone.
    fn max_separation(&self, other: &Polygon) -> (f32, usize) {
        let mut best = (f32::MIN, 0);
        for (i, (&n, &v)) in self.normals.iter().zip(&self.vertices).enumerate() {
            let s = other.vertices.iter().map(|&w| dot(n, sub(w, v))).fold(f32::MAX, f32::min);
            if s > best.0 {
                best = (s, i);
            }
        }
        best
    }
}

#[derive(Clone, Copy)]
struct Point {
    position: Vec2,
    separation: f32,
}

/// Contact entre un solide (A) et le corps (B) ; normale dirigée vers le corps.
struct Manifold {
    normal: Vec2,
    points: Vec<Point>,
}

/// Collision.CollidePolygons.
fn collide(a: &Polygon, b: &Polygon) -> Option<Manifold> {
    let total = 2.0 * POLYGON_RADIUS;
    let (separation_a, edge_a) = a.max_separation(b);
    let (separation_b, edge_b) = b.max_separation(a);
    if separation_a > total || separation_b > total {
        return None;
    }
    let flip = separation_b > 0.98 * separation_a + 0.001;
    let (reference, incident, edge) = if flip { (b, a, edge_b) } else { (a, b, edge_a) };
    let normal = reference.normals[edge];
    // Face incidente : la plus opposée à la normale de référence.
    let j = (0..incident.normals.len()).min_by(|&i, &k| dot(normal, incident.normals[i]).total_cmp(&dot(normal, incident.normals[k])))?;
    let mut segment = [incident.vertices[j], incident.vertices[(j + 1) % incident.vertices.len()]];
    let v1 = reference.vertices[edge];
    let v2 = reference.vertices[(edge + 1) % reference.vertices.len()];
    let tangent = (-normal.1, normal.0);
    // Découpe par les deux plans latéraux de la face de référence.
    for (side, offset) in [((-tangent.0, -tangent.1), -dot(tangent, v1) + total), (tangent, dot(tangent, v2) + total)] {
        let d = segment.map(|p| dot(side, p) - offset);
        if d[0] > 0.0 && d[1] > 0.0 {
            return None;
        }
        for i in 0..2 {
            if d[i] > 0.0 {
                let t = d[i] / (d[i] - d[1 - i]);
                segment[i] = add(segment[i], mul(sub(segment[1 - i], segment[i]), t));
            }
        }
    }
    let points: Vec<Point> = segment
        .iter()
        .filter_map(|&p| {
            let separation = dot(normal, sub(p, v1)) - total;
            (separation <= 0.0).then_some(Point { position: p, separation })
        })
        .collect();
    let normal = if flip { (-normal.0, -normal.1) } else { normal };
    (!points.is_empty()).then_some(Manifold { normal, points })
}

pub struct Solid {
    pub shape: Polygon,
    /// Marche d'escalier (isStep) : Brushes.StepOnCollision.
    pub step: bool,
    /// Traversable par dessous.
    pub top_only: bool,
}

pub struct Body {
    pub position: Vec2,
    pub velocity: Vec2,
    pub force: Vec2,
    pub friction: f32,
    mass: f32,
    shape: Polygon,
    /// Impulsions du pas précédent : (solide, normale, tangente).
    impulses: Vec<(usize, f32, f32)>,
}

/// Contact vu après un pas : normale (vers le corps).
pub struct Touch {
    pub normal: Vec2,
}

impl Body {
    /// Corps de personnage : ellipse de 32 côtés, densité = Class.Density / 2.
    pub fn character(position: Vec2, width: f32, height: f32, density: f32) -> Option<Self> {
        let shape = Polygon::new(ellipse(width / 2.0, height / 2.0, 32))?;
        let mass = shape.area().abs() * density;
        Some(Body { position, velocity: (0.0, 0.0), force: (0.0, 0.0), friction: 4.0, mass, shape, impulses: vec![] })
    }

    fn contacts(&self, solids: &[Solid]) -> Vec<(usize, Manifold)> {
        let body = self.shape.translated(self.position);
        solids
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let m = collide(&s.shape, &body)?;
                if s.step {
                    let x = m.points[0].position.0;
                    let behind = x < self.position.0 && s.shape.center.0 < self.position.0;
                    let ahead = x > self.position.0 && s.shape.center.0 > self.position.0;
                    if behind || ahead {
                        return None;
                    }
                }
                // Approximation : seulement par le dessus, en descendant.
                if s.top_only && (m.normal.1 > -0.5 || self.velocity.1 < -0.1) {
                    return None;
                }
                Some((i, m))
            })
            .collect()
    }

    /// Island.Solve pour un seul corps dynamique sans rotation.
    fn solve(&mut self, solids: &[Solid], dt: f32) -> Vec<Touch> {
        let contacts = self.contacts(solids);
        self.velocity = add(self.velocity, mul(add((0.0, GRAVITY), mul(self.force, 1.0 / self.mass)), dt));
        // Sans rotation, le solveur par blocs est dégénéré : Farseer garde un seul point.
        let mut constraints: Vec<(usize, Vec2, f32, f32)> = contacts
            .iter()
            .map(|(i, m)| {
                let old = self.impulses.iter().find(|c| c.0 == *i);
                let (pn, pt) = old.map_or((0.0, 0.0), |c| (c.1, c.2));
                (*i, m.normal, pn, pt)
            })
            .collect();
        for &(_, n, pn, pt) in &constraints {
            let t = (n.1, -n.0);
            self.velocity = add(self.velocity, mul(add(mul(n, pn), mul(t, pt)), 1.0 / self.mass));
        }
        let friction = (self.friction * STATIC_FRICTION).sqrt();
        for _ in 0..VELOCITY_ITERATIONS {
            for (_, n, pn, pt) in &mut constraints {
                let t = (n.1, -n.0);
                let limit = friction * *pn;
                let new = (*pt - self.mass * dot(self.velocity, t)).clamp(-limit, limit);
                self.velocity = add(self.velocity, mul(t, (new - *pt) / self.mass));
                *pt = new;
                let new = (*pn - self.mass * dot(self.velocity, *n)).max(0.0);
                self.velocity = add(self.velocity, mul(*n, (new - *pn) / self.mass));
                *pn = new;
            }
        }
        self.impulses = constraints.iter().map(|c| (c.0, c.2, c.3)).collect();

        let travel = mul(self.velocity, dt);
        let length = travel.0.hypot(travel.1);
        if length > MAX_TRANSLATION {
            self.velocity = mul(self.velocity, MAX_TRANSLATION / length);
        }
        let before = self.position;
        self.position = add(self.position, mul(self.velocity, dt));
        for _ in 0..POSITION_ITERATIONS {
            let mut worst = 0.0_f32;
            for (_, m) in &contacts {
                for p in &m.points {
                    let separation = p.separation + dot(sub(self.position, before), m.normal);
                    worst = worst.min(separation);
                    let c = (BAUMGARTE * (separation + LINEAR_SLOP)).clamp(-MAX_CORRECTION, 0.0);
                    self.position = sub(self.position, mul(m.normal, c));
                }
            }
            if worst >= -1.5 * LINEAR_SLOP {
                break;
            }
        }
        contacts.into_iter().map(|(_, m)| Touch { normal: m.normal }).collect()
    }

    /// World.Step. Le calcul continu (TOI) de Farseer est remplacé par des sous-pas.
    pub fn step(&mut self, solids: &[Solid], dt: f32) -> Vec<Touch> {
        let speed = self.velocity.0.hypot(self.velocity.1) + GRAVITY * dt;
        let parts = ((speed * dt / 0.4).ceil() as usize).clamp(1, 8);
        let mut touches = Vec::new();
        for _ in 0..parts {
            touches = self.solve(solids, dt / parts as f32);
        }
        self.force = (0.0, 0.0);
        touches
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(x: f32, y: f32, w: f32, h: f32) -> Solid {
        let v = rounded_rectangle(w, h, 0.2, 0.2, 2).into_iter().map(|v| add(v, (x, y))).collect();
        Solid { shape: Polygon::new(v).unwrap(), step: false, top_only: false }
    }

    fn run(body: &mut Body, solids: &[Solid], steps: usize) -> Vec<Touch> {
        (0..steps).map(|_| body.step(solids, STEP)).last().unwrap()
    }

    #[test]
    fn formes_de_farseer() {
        assert_eq!(ellipse(2.0, 1.0, 32).len(), 32);
        assert_eq!(rounded_rectangle(4.0, 2.0, 0.2, 0.2, 2).len(), 16);
        assert!(Polygon::new(rounded_rectangle(4.0, 2.0, 0.2, 0.2, 2)).unwrap().area() > 7.9);
    }

    #[test]
    fn tombe_et_se_pose() {
        let floor = [block(0.0, 10.0, 40.0, 1.0)];
        let mut body = Body::character((0.0, 0.0), 3.5, 7.25, 0.25).unwrap();
        let touches = run(&mut body, &floor, 120);
        // Dessus du sol à 9,5 : centre à une demi-hauteur au-dessus.
        assert!((body.position.1 - (9.5 - 3.625)).abs() < 0.05, "{:?}", body.position);
        assert!(body.velocity.1.abs() < 0.1 && touches.iter().any(|t| t.normal.1 < -0.9));
    }

    #[test]
    fn frottement_et_mur() {
        let solids = [block(0.0, 10.0, 80.0, 1.0), block(10.0, 5.0, 1.0, 9.0)];
        let mut body = Body::character((0.0, 5.8), 3.5, 7.25, 0.25).unwrap();
        run(&mut body, &solids, 30);
        body.velocity.0 = 10.0;
        run(&mut body, &solids, 30);
        assert!(body.velocity.0.abs() < 0.1 && body.position.0 > 0.2, "{:?} {:?}", body.position, body.velocity);
        for _ in 0..200 {
            body.force = (4465.0, 0.0);
            body.step(&solids, STEP);
        }
        // Le mur va de 9,5 à 10,5.
        assert!((body.position.0 - 7.75).abs() < 0.3, "{:?}", body.position);
    }
}
