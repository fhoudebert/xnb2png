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
/// Vitesse à laquelle une plateforme traversée par dessous hisse le corps. Farseer le remonte
/// en deux pas, ce qui se voit comme un saut.
const HOIST: f32 = 12.0;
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

    pub fn contains(&self, p: Vec2) -> bool {
        self.normals.iter().zip(&self.vertices).all(|(&n, &v)| dot(n, sub(p, v)) <= 0.0)
    }

    /// Rectangle de centre et d'angle donnés.
    pub fn rectangle(center: Vec2, (w, h): Vec2, rotation: f32) -> Option<Self> {
        let (s, c) = rotation.sin_cos();
        let corner = |x: f32, y: f32| add(center, (x * c - y * s, x * s + y * c));
        Polygon::new(vec![corner(-w / 2.0, -h / 2.0), corner(w / 2.0, -h / 2.0), corner(w / 2.0, h / 2.0), corner(-w / 2.0, h / 2.0)])
    }

    /// Vrai si les deux polygones se recouvrent.
    pub fn overlaps(&self, other: &Polygon) -> bool {
        self.max_separation(other).0 <= 0.0 && other.max_separation(self).0 <= 0.0
    }

    /// Ordonnée du point le plus haut.
    pub fn top(&self) -> f32 {
        self.vertices.iter().map(|v| v.1).fold(f32::MAX, f32::min)
    }

    /// Vrai si le segment ab entre dans le polygone.
    pub fn crossed(&self, a: Vec2, b: Vec2) -> bool {
        self.entry(a, b).is_some()
    }

    /// Où le segment ab entre dans le polygone (0 : en a, 1 : en b) et la normale de la face.
    /// La normale est nulle si a est déjà dedans.
    pub fn entry(&self, a: Vec2, b: Vec2) -> Option<(f32, Vec2)> {
        let (mut enter, mut leave) = (0.0_f32, 1.0_f32);
        let mut face = (0.0, 0.0);
        for (&n, &v) in self.normals.iter().zip(&self.vertices) {
            let (da, db) = (dot(n, sub(a, v)), dot(n, sub(b, v)));
            if da > 0.0 && db > 0.0 {
                return None;
            }
            let t = da / (da - db);
            if da > 0.0 {
                if t > enter {
                    (enter, face) = (t, n);
                }
            } else if db > 0.0 {
                leave = leave.min(t);
            }
        }
        (enter <= leave).then_some((enter, face))
    }

    /// Tourné de `angle` autour de `from`, qui vient en `to`.
    pub fn moved(&self, from: Vec2, to: Vec2, angle: f32) -> Polygon {
        let (s, c) = angle.sin_cos();
        let turn = |v: Vec2| (v.0 * c - v.1 * s, v.0 * s + v.1 * c);
        Polygon {
            vertices: self.vertices.iter().map(|&v| add(to, turn(sub(v, from)))).collect(),
            normals: self.normals.iter().map(|&n| turn(n)).collect(),
            center: add(to, turn(sub(self.center, from))),
        }
    }

    pub fn translated(&self, by: Vec2) -> Polygon {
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

/// Règle de collision d'un solide (ApotheonGame : un rappel par type de brosse).
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Plain,
    /// Traversable par dessous et avec Bas + saut.
    TopOnly,
    /// VLadder : ne retient que si l'on monte, ou descend dessus. `top` : bord haut.
    VLadder { top: f32 },
    /// Climbable : solide, sauf quand on descend au travers.
    Ladder,
    /// isStep : marche d'escalier.
    Step,
    /// InvisibleWall_player : n'arrête que le joueur, et rien d'autre ne le voit.
    Glass,
    /// InvisibleWall_giants et InvisibleWall_horses : ils n'arrêtent qu'eux.
    Ledge,
    Fence,
    /// InvisibleWall ordinaire : il arrête le joueur et les géants.
    Pane,
    /// Coque d'un bateau : IgnoreBoatCollision la traverse.
    Hull,
}

/// SurfaceSound : sur quoi l'on marche.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Surface {
    #[default]
    Hard,
    Grass,
    Shallow,
}

pub struct Solid {
    pub shape: Polygon,
    pub surface: Surface,
    pub kind: Kind,
    /// Mur que l'on peut escalader.
    pub climbable: bool,
    /// Déplacement de ce pas, s'il est porté par un mobile.
    pub motion: Vec2,
    /// Monte-charge : qui s'y tient traverse les plateformes.
    pub lift: bool,
}

/// Ce que foule un corps dont les pieds sont en (x, y).
pub fn underfoot(solids: &[Solid], x: f32, y: f32) -> Surface {
    let floors = solids.iter().filter(|s| !matches!(s.kind, Kind::Glass | Kind::Ledge | Kind::Fence | Kind::Pane)).filter_map(|s| Some((s.shape.entry((x, y - 1.0), (x, y + 1.5))?.0, s.surface)));
    floors.min_by(|a, b| a.0.total_cmp(&b.0)).map_or(Surface::Hard, |f| f.1)
}

/// Hauteur du premier sol rencontré en descendant de (x, from) à (x, to), plateformes comprises.
pub fn support(solids: &[Solid], x: f32, from: f32, to: f32) -> Option<f32> {
    let floors = solids.iter().filter(|s| !matches!(s.kind, Kind::VLadder { .. } | Kind::Glass | Kind::Ledge | Kind::Fence)).filter_map(|s| s.shape.entry((x, from), (x, to)));
    floors.filter(|(_, n)| n.1 < -0.3).map(|(t, _)| from + (to - from) * t).min_by(f32::total_cmp)
}

impl Solid {
    /// Vrai pour ce qui arrête une arme ou un regard : ni plateforme, ni échelle traversable.
    pub fn opaque(&self) -> bool {
        matches!(self.kind, Kind::Plain | Kind::Ladder | Kind::Hull)
    }
}

/// Commandes et état du personnage que lisent les rappels de collision.
#[derive(Clone, Copy, Default)]
pub struct Intent {
    pub up: bool,
    pub down: bool,
    pub jumping_down: bool,
    pub airborne: bool,
    /// Sur un mur, en poussant vers lui.
    pub holding_wall: bool,
    /// Le sol actuel est une plateforme TopOnly.
    pub on_top_only: bool,
}

pub struct Body {
    pub position: Vec2,
    pub velocity: Vec2,
    pub force: Vec2,
    pub friction: f32,
    pub intent: Intent,
    pub crouched: bool,
    /// C'est le joueur : les murs invisibles l'arrêtent.
    pub hero: bool,
    /// IgnoreBoatCollision : les bateaux ne l'arrêtent pas.
    pub wades: bool,
    /// Géant, cheval : les murs invisibles faits pour eux.
    pub giant: bool,
    pub hoofed: bool,
    mass: f32,
    height: f32,
    standing: Polygon,
    crouching: Polygon,
    /// Contacts acceptés au pas précédent : (solide, impulsions normale et tangente).
    impulses: Vec<(usize, f32, f32)>,
    /// Plateformes traversées : ignorées tant que le corps les recouvre.
    dropped: Vec<usize>,
    /// Solide sur lequel il se tient, et mur qu'il touche.
    ground: Option<usize>,
    wall: Option<usize>,
}

/// Contact vu après un pas : normale (vers le corps), premier point et solide.
pub struct Touch {
    pub normal: Vec2,
    pub point: Vec2,
    pub solid: usize,
}

impl Body {
    /// Personnage : ellipse de 32 côtés et seconde ellipse accroupie, densité Class.Density / 2.
    /// La seconde compte dans la masse même quand elle n'est qu'un capteur.
    pub fn character(position: Vec2, width: f32, height: f32, density: f32) -> Option<Self> {
        let standing = Polygon::new(ellipse(width / 2.0, height / 2.0, 32))?;
        let crouching = Polygon::new(ellipse(width / 2.0, height / 3.0, 32))?.translated((0.0, height / 6.0));
        let mass = (standing.area().abs() + crouching.area().abs()) * density;
        Some(Body {
            position,
            velocity: (0.0, 0.0),
            force: (0.0, 0.0),
            friction: 4.0,
            intent: Intent::default(),
            crouched: false,
            hero: false,
            wades: false,
            giant: false,
            hoofed: false,
            mass,
            height,
            standing,
            crouching,
            impulses: vec![],
            dropped: vec![],
            ground: None,
            wall: None,
        })
    }

    /// Force de la pesanteur sur le corps.
    pub fn weight(&self) -> f32 {
        self.mass * GRAVITY
    }

    /// Règle d'acceptation d'un contact qui commence.
    fn accepts(&self, solid: &Solid, m: &Manifold) -> bool {
        let point = m.points[0].position;
        let intent = self.intent;
        match solid.kind {
            Kind::Plain => true,
            Kind::Glass => self.hero,
            Kind::Hull => !self.wades,
            Kind::Ledge => self.giant,
            Kind::Pane => self.giant || self.hero,
            Kind::Fence => self.hoofed,
            Kind::Ladder => !intent.jumping_down,
            Kind::Step => {
                let center = solid.shape.center.0;
                let x = self.position.0;
                !((point.0 < x && center < x) || (point.0 > x && center > x))
            }
            Kind::TopOnly => {
                point.1 > self.position.1 + self.height / 4.0
                    && !intent.jumping_down
                    && !intent.holding_wall
                    && !(intent.airborne && self.velocity.1 < -1.0 && self.velocity.0.abs() < 30.0)
            }
            Kind::VLadder { top } => {
                let drop = intent.down && (intent.airborne || intent.on_top_only);
                // Pas par un contact venu du dessus de la tête, ni près du sommet.
                m.normal.1 < 0.9
                    && !intent.jumping_down
                    && (drop || point.1 >= top + 2.0)
                    && (intent.up || (intent.down && solid.shape.center.1 > self.position.1))
            }
        }
    }

    fn contacts(&mut self, solids: &[Solid]) -> Vec<(usize, Manifold)> {
        let shape = if self.crouched { &self.crouching } else { &self.standing };
        let body = shape.translated(self.position);
        // Jugé avec la forme debout : s'accroupir ne doit pas faire oublier une plateforme.
        let standing = self.standing.translated(self.position);
        self.dropped.retain(|&i| solids.get(i).is_some_and(|s| collide(&s.shape, &standing).is_some()));
        let mut found = Vec::new();
        let lifted = self.ground.is_some_and(|g| solids.get(g).is_some_and(|s| s.lift));
        for (i, s) in solids.iter().enumerate() {
            if lifted && s.kind == Kind::TopOnly {
                continue;
            }
            let Some(m) = collide(&s.shape, &body) else { continue };
            // Bas + saut rompt les contacts des plateformes et des échelles.
            let passable = matches!(s.kind, Kind::TopOnly | Kind::Ladder | Kind::VLadder { .. });
            if passable && self.intent.jumping_down && !self.dropped.contains(&i) {
                self.dropped.push(i);
            }
            // Farseer n'interroge le rappel qu'au début du contact.
            let touching = self.impulses.iter().any(|c| c.0 == i);
            if !self.dropped.contains(&i) && (touching || self.accepts(s, &m)) {
                found.push((i, m));
            }
        }
        found
    }

    /// Vrai si un des trois points au-dessus de la tête est dans un solide : on reste accroupi.
    pub fn head_blocked(&self, solids: &[Solid], width: f32) -> bool {
        let y = self.position.1 - self.height / 2.0;
        [-0.45, 0.45, 0.0].iter().any(|dx| {
            let p = (self.position.0 + dx * width, y);
            solids.iter().any(|s| !matches!(s.kind, Kind::TopOnly | Kind::Glass | Kind::Ledge | Kind::Fence) && s.shape.contains(p))
        })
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
            for (i, m) in &contacts {
                let hoisted = solids[*i].kind == Kind::TopOnly && m.points.iter().any(|p| p.separation < -0.3);
                let limit = if hoisted { HOIST * dt / (POSITION_ITERATIONS * m.points.len()) as f32 } else { MAX_CORRECTION };
                for p in &m.points {
                    let separation = p.separation + dot(sub(self.position, before), m.normal);
                    worst = worst.min(separation);
                    let c = (BAUMGARTE * (separation + LINEAR_SLOP)).clamp(-limit, 0.0);
                    self.position = sub(self.position, mul(m.normal, c));
                }
            }
            if worst >= -1.5 * LINEAR_SLOP {
                break;
            }
        }
        contacts.into_iter().map(|(i, m)| Touch { normal: m.normal, point: m.points[0].position, solid: i }).collect()
    }

    /// World.Step. Le calcul continu (TOI) de Farseer est remplacé par des sous-pas.
    pub fn step(&mut self, solids: &[Solid], dt: f32) -> Vec<Touch> {
        // LastGroundEntityLastPosition : le sol emmène ce qu'il porte, et le mur ce qui s'y accroche.
        let motion = |i: Option<usize>| i.and_then(|i| solids.get(i)).map_or((0.0, 0.0), |s| s.motion);
        let by = if self.ground.is_some() { motion(self.ground) } else if self.intent.holding_wall { motion(self.wall) } else { (0.0, 0.0) };
        if by.0.hypot(by.1) < 1.0 {
            self.position = add(self.position, by);
        }
        let speed = self.velocity.0.hypot(self.velocity.1) + GRAVITY * dt;
        let parts = ((speed * dt / 0.4).ceil() as usize).clamp(1, 8);
        let mut touches = Vec::new();
        for _ in 0..parts {
            touches = self.solve(solids, dt / parts as f32);
        }
        self.force = (0.0, 0.0);
        self.ground = touches.iter().filter(|t| t.normal.1 < -0.3).min_by(|a, b| a.normal.1.total_cmp(&b.normal.1)).map(|t| t.solid);
        self.wall = touches.iter().find(|t| t.normal.0.abs() > 0.7).map(|t| t.solid);
        touches
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(x: f32, y: f32, w: f32, h: f32) -> Solid {
        let v = rounded_rectangle(w, h, 0.2, 0.2, 2).into_iter().map(|v| add(v, (x, y))).collect();
        Solid { shape: Polygon::new(v).unwrap(), kind: Kind::Plain, climbable: false, motion: (0.0, 0.0), lift: false, surface: Default::default() }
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

    #[test]
    fn un_sol_mobile_emmene_le_corps() {
        let mut floor = [block(0.0, 10.0, 20.0, 1.0)];
        let mut body = Body::character((0.0, 5.8), 3.5, 7.25, 0.25).unwrap();
        run(&mut body, &floor, 30);
        let start = body.position;
        for _ in 0..60 {
            let by = (0.2, -0.3);
            (floor[0].shape, floor[0].motion) = (floor[0].shape.translated(by), by);
            body.step(&floor, STEP);
        }
        let moved = sub(body.position, start);
        assert!((moved.0 - 12.0).abs() < 0.3 && (moved.1 + 18.0).abs() < 0.3, "{moved:?}");
    }

    #[test]
    fn hissage_progressif() {
        let mut platform = block(0.0, 10.0, 40.0, 0.5);
        platform.kind = Kind::TopOnly;
        // Les pieds 2 unités sous le dessus : il remonte sans saut visible.
        let rest = 9.75 - 3.625;
        let mut body = Body::character((0.0, rest + 2.0), 3.5, 7.25, 0.25).unwrap();
        let mut last = body.position.1;
        for _ in 0..30 {
            body.step(&[Solid { shape: platform.shape.clone(), ..platform }], STEP);
            assert!(last - body.position.1 <= HOIST * STEP * 1.5, "{} -> {}", last, body.position.1);
            last = body.position.1;
        }
        assert!((last - rest).abs() < 0.05, "{last}");
    }

    #[test]
    fn recouvrement_et_segment() {
        let a = Polygon::rectangle((0.0, 0.0), (2.0, 2.0), 0.0).unwrap();
        // Coin à 1,41 du centre une fois tourné.
        assert!(a.overlaps(&Polygon::rectangle((2.3, 0.0), (2.0, 2.0), std::f32::consts::FRAC_PI_4).unwrap()));
        assert!(!a.overlaps(&Polygon::rectangle((2.3, 0.0), (2.0, 2.0), 0.0).unwrap()));
        assert!(a.crossed((-3.0, 0.5), (3.0, 0.5)) && !a.crossed((-3.0, 0.5), (-1.5, 0.5)) && !a.crossed((-3.0, 2.0), (3.0, 2.0)));
    }

    #[test]
    fn masse_des_deux_ellipses() {
        let body = Body::character((0.0, 0.0), 3.5, 7.25, 0.25).unwrap();
        assert!((body.mass - 8.25).abs() < 0.1, "{}", body.mass);
    }

    #[test]
    fn plateforme_traversable() {
        let mut platform = block(0.0, 10.0, 40.0, 0.5);
        platform.kind = Kind::TopOnly;
        let solids = [platform, block(0.0, 20.0, 40.0, 1.0)];
        // Elle retient un corps qui tombe dessus.
        let mut body = Body::character((0.0, 0.0), 3.5, 7.25, 0.25).unwrap();
        run(&mut body, &solids, 120);
        assert!((body.position.1 - (9.75 - 3.625)).abs() < 0.05, "{:?}", body.position);
        // Bas + saut : on passe au travers jusqu'au sol.
        body.intent.jumping_down = true;
        // Un appui bref suffit : la plateforme reste ignorée tant qu'on la traverse.
        run(&mut body, &solids, 1);
        body.intent.jumping_down = false;
        run(&mut body, &solids, 120);
        assert!((body.position.1 - (19.5 - 3.625)).abs() < 0.05, "{:?}", body.position);
    }
}
