//! Effets de particules (Content/Particles, au format XML de Project Mercury) : feu, explosions, morsures.
use crate::character::find;
use crate::level::{Camera, UNIT};
use crate::loot::Dice;
use crate::physics::{Vec2, STEP};
use crate::scene::{Mode, Vertex};
use crate::xnb::{self, Texture};
use roxmltree::{Document, Node};
use std::collections::{BTreeSet, HashMap};
use std::f32::consts::TAU;
use std::fs;
use std::path::Path;

/// Les effets portés ; les autres (sang, poussière, décor) ne le sont pas encore.
const EFFECTS: &[&str] = &["impact-stomp", "impact-stomp-small", "background-invuln-fire", "divine-gateopen", "fire-lamp", "moon-burst", "dust-spawn", "flora-explosion", "impact-splash", "background-statue-fall", "divine-burst", "fire-magic", "divine-glow", "bleed-explosion-feathers", "bleed-explosion-chunks", "fire-status", "fire-oilsplash", "fire-fuse", "swim-bubbles", "soundwave", "explosion-med", "explosion-small", "bite", "lightning-bolt01", "lightning-weapon", "lightning-charge", "lightning-blast-med", "background-invuln-lightning", "goddeath", "impact-ground", "bleed-explosion"];
/// Au-delà, les nouvelles particules sont ignorées.
const MOST: usize = 4000;

/// VariableFloat : valeur, et écart possible de part et d'autre.
#[derive(Clone, Copy, Default)]
struct Spread(f32, f32);

impl Spread {
    fn draw(self, dice: &mut Dice) -> f32 {
        self.0 + self.1 * (dice.roll() * 2.0 - 1.0)
    }
}

/// Valeur au début, au milieu et à la fin de la vie ; `at` : instant du milieu, de 0 à 1.
#[derive(Clone, Copy)]
struct Curve<const N: usize> {
    points: [[f32; N]; 3],
    at: f32,
}

impl<const N: usize> Curve<N> {
    fn line(from: [f32; N], to: [f32; N]) -> Self {
        Curve { points: [from, to, to], at: 1.0 }
    }

    fn value(&self, age: f32) -> [f32; N] {
        let [a, b, c] = &self.points;
        let (from, to, u) = if age < self.at { (a, b, age / self.at) } else { (b, c, (age - self.at) / (1.0 - self.at).max(1e-3)) };
        std::array::from_fn(|i| from[i] + (to[i] - from[i]) * u)
    }
}

/// D'où partent les particules, et vers où.
#[derive(Clone, Copy)]
enum Source {
    Point,
    /// CircleEmitter : rayon, sur le bord seulement, en s'éloignant du centre.
    Circle(f32, bool, bool),
    /// LineEmitter : demi-longueur et angle ; droit devant elle (Rectilinear), des deux côtés ou non.
    Line(f32, f32, bool, bool),
}

struct Emitter {
    image: usize,
    /// Largeur et hauteur rapportées à la largeur : l'échelle d'une particule est sa largeur en pixels.
    shape: (f32, f32),
    term: f32,
    quantity: usize,
    speed: Spread,
    color: [f32; 3],
    opacity: Spread,
    scale: Spread,
    rotation: Spread,
    impulse: Vec2,
    offset: Vec2,
    period: f32,
    source: Source,
    adds: bool,
    gravity: Vec2,
    damping: f32,
    spin: f32,
    /// TrajectoryRotationModifier : tournée dans le sens de sa marche.
    follows: Option<f32>,
    colors: Option<Curve<3>>,
    opacities: Option<Curve<1>>,
    scales: Option<Curve<1>>,
}

struct Particle {
    effect: usize,
    emitter: usize,
    age: f32,
    /// En pixels, comme la vitesse.
    position: Vec2,
    velocity: Vec2,
    rotation: f32,
    scale: f32,
    opacity: f32,
}

/// Les effets chargés et les particules en vie.
pub struct Particles {
    names: HashMap<String, usize>,
    effects: Vec<Vec<Emitter>>,
    list: Vec<Particle>,
    dice: Dice,
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(name))
}

fn text<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(n, name)?.text().map(str::trim)
}

/// Les nombres d'un champ, séparés par des espaces.
fn numbers<const N: usize>(n: Node, name: &str) -> Option<[f32; N]> {
    let list: Vec<f32> = text(n, name)?.split_whitespace().filter_map(|t| t.parse().ok()).collect();
    list.try_into().ok()
}

fn emitter(item: Node, image: usize, size: (u32, u32)) -> Emitter {
    let one = |n: Node, name: &str| numbers::<1>(n, name).map_or(0.0, |[v]| v);
    let pair = |name: &str| numbers::<2>(item, name).map_or((0.0, 0.0), |[x, y]| (x, y));
    let spread = |name: &str| child(item, name).map_or(Spread::default(), |v| Spread(one(v, "Value"), one(v, "Variation")));
    let on = |name: &str| text(item, name).is_some_and(|t| t.eq_ignore_ascii_case("true"));
    let circle = item.attribute("Type").is_some_and(|t| t.ends_with("CircleEmitter"));
    let line = item.attribute("Type").is_some_and(|t| t.ends_with("LineEmitter"));
    let mut e = Emitter {
        image,
        shape: (1.0, size.1 as f32 / size.0.max(1) as f32),
        term: one(item, "Term").max(STEP),
        quantity: one(item, "ReleaseQuantity") as usize,
        speed: spread("ReleaseSpeed"),
        color: child(item, "ReleaseColour").and_then(|c| numbers(c, "Value")).unwrap_or([1.0; 3]),
        opacity: spread("ReleaseOpacity"),
        scale: spread("ReleaseScale"),
        rotation: spread("ReleaseRotation"),
        impulse: pair("ReleaseImpulse"),
        offset: pair("TriggerOffset"),
        period: one(item, "MinimumTriggerPeriod"),
        source: if line { Source::Line(one(item, "Length") / 2.0, one(item, "Angle"), on("Rectilinear"), on("EmitBothWays")) } else if circle { Source::Circle(one(item, "Radius"), on("Ring"), on("Radiate")) } else { Source::Point },
        adds: text(item, "BlendMode") == Some("Add"),
        gravity: (0.0, 0.0),
        damping: 0.0,
        spin: 0.0,
        follows: None,
        colors: None,
        opacities: None,
        scales: None,
    };
    for m in child(item, "Modifiers").into_iter().flat_map(|m| m.children().filter(Node::is_element)) {
        let v = |name: &str| [one(m, name)];
        let c = |name: &str| numbers::<3>(m, name).unwrap_or([1.0; 3]);
        let kind = m.attribute("Type").unwrap_or("");
        match kind.rsplit([':', '.']).next().unwrap_or("") {
            "LinearGravityModifier" => e.gravity = numbers::<2>(m, "Gravity").map_or((0.0, 0.0), |[x, y]| (x, y)),
            "DampingModifier" => e.damping = one(m, "DampingCoefficient"),
            "RotationModifier" => e.spin = one(m, "RotationRate"),
            "TrajectoryRotationModifier" => e.follows = Some(one(m, "RotationOffset")),
            "OpacityModifier" => e.opacities = Some(Curve::line(v("Initial"), v("Ultimate"))),
            "ScaleModifier" => e.scales = Some(Curve::line(v("InitialScale"), v("UltimateScale"))),
            "ColourModifier" => e.colors = Some(Curve::line(c("InitialColour"), c("UltimateColour"))),
            "OpacityInterpolatorModifier" => e.opacities = Some(Curve { points: [v("InitialOpacity"), v("MiddleOpacity"), v("FinalOpacity")], at: one(m, "MiddlePosition") }),
            "ColourInterpolatorModifier" => e.colors = Some(Curve { points: [c("InitialColour"), c("MiddleColour"), c("FinalColour")], at: one(m, "MiddlePosition") }),
            _ => {}
        }
    }
    e
}

/// Le rendu attend des couleurs déjà multipliées par l'alpha.
fn premultiply(t: &mut Texture) {
    if t.rgba.chunks_exact(4).any(|p| p[..3].iter().any(|c| *c > p[3])) {
        for p in t.rgba.chunks_exact_mut(4) {
            let a = u16::from(p[3]);
            for c in &mut p[..3] {
                *c = (u16::from(*c) * a / 255) as u8;
            }
        }
    }
}

impl Particles {
    /// Charge les effets ; un fichier absent ne fait que priver de l'image.
    pub fn load(content: &Path, wanted: impl Iterator<Item = String>, textures: &mut Vec<Texture>, seed: u64) -> Self {
        let mut images: HashMap<String, (usize, (u32, u32))> = HashMap::new();
        let mut out = Particles { names: HashMap::new(), effects: vec![], list: vec![], dice: Dice::new(seed) };
        let all: BTreeSet<String> = EFFECTS.iter().map(|e| e.to_string()).chain(wanted).collect();
        for name in all {
            let Some(xml) = find(content, &format!("Particles/{name}.xml")).and_then(|p| fs::read_to_string(p).ok()) else {
                eprintln!("effet absent : Particles/{name}.xml");
                continue;
            };
            let Ok(doc) = Document::parse(xml.trim_start_matches('\u{feff}')) else { continue };
            let items = child(doc.root_element(), "Asset").into_iter().flat_map(|a| a.children().filter(|n| n.has_tag_name("Item")));
            let mut emitters = Vec::new();
            for item in items {
                let Some(file) = text(item, "ParticleTextureAssetName") else { continue };
                if !images.contains_key(file) {
                    let data = find(content, &format!("Particles/Textures/{file}.xnb")).and_then(|p| fs::read(p).ok());
                    let Some(mut t) = data.and_then(|d| xnb::read_texture(&d).ok()) else { continue };
                    premultiply(&mut t);
                    images.insert(file.to_string(), (textures.len(), (t.width, t.height)));
                    textures.push(t);
                }
                let (image, size) = images[file];
                emitters.push(emitter(item, image, size));
            }
            out.names.insert(name, out.effects.len());
            out.effects.push(emitters);
        }
        out
    }

    /// Déclenche un effet en `at` (unités du monde). `age` : depuis quand il dure, s'il se répète
    /// à chaque pas ; chaque émetteur suit alors son MinimumTriggerPeriod.
    pub fn trigger(&mut self, name: &str, at: Vec2, age: Option<f32>) {
        self.repeat(name, at, age, 0.0);
    }

    /// Le même, déclenché tous les `every` : un émetteur plus lent saute des tours.
    pub fn repeat(&mut self, name: &str, at: Vec2, age: Option<f32>, every: f32) {
        let Some(&effect) = self.names.get(name) else { return };
        for (i, e) in self.effects[effect].iter().enumerate() {
            let period = if every > 0.0 { (e.period / every - 0.01).ceil().max(1.0) * every } else { e.period };
            let due = age.is_none_or(|a| period <= STEP || (a / period).floor() != ((a - STEP) / period).floor());
            if !due || self.list.len() + e.quantity > MOST {
                continue;
            }
            for _ in 0..e.quantity {
                let dice = &mut self.dice;
                let (s, c) = (dice.roll() * TAU).sin_cos();
                let (offset, way) = match e.source {
                    Source::Point => ((0.0, 0.0), (c, s)),
                    Source::Line(half, angle, straight, both) => {
                        let (sa, ca) = angle.sin_cos();
                        let u = half * (dice.roll() * 2.0 - 1.0);
                        let side = if both && dice.roll() < 0.5 { -1.0 } else { 1.0 };
                        ((ca * u, sa * u), if straight { (sa * side, -ca * side) } else { (c, s) })
                    }
                    Source::Circle(radius, ring, radiates) => {
                        let r = if ring { radius } else { radius * dice.roll() };
                        let (s2, c2) = (dice.roll() * TAU).sin_cos();
                        ((c * r, s * r), if radiates { (c, s) } else { (c2, s2) })
                    }
                };
                let speed = e.speed.draw(dice);
                self.list.push(Particle {
                    effect,
                    emitter: i,
                    age: 0.0,
                    position: (at.0 * UNIT + e.offset.0 + offset.0, at.1 * UNIT + e.offset.1 + offset.1),
                    velocity: (way.0 * speed + e.impulse.0, way.1 * speed + e.impulse.1),
                    rotation: e.rotation.draw(dice),
                    scale: e.scale.draw(dice),
                    opacity: e.opacity.draw(dice),
                });
            }
        }
    }

    /// Un pas de 1/60 s.
    pub fn update(&mut self) {
        for p in &mut self.list {
            let e = &self.effects[p.effect][p.emitter];
            p.age += STEP / e.term;
            let slow = (1.0 - e.damping * STEP).max(0.0);
            p.velocity = ((p.velocity.0 + e.gravity.0 * STEP) * slow, (p.velocity.1 + e.gravity.1 * STEP) * slow);
            p.position = (p.position.0 + p.velocity.0 * STEP, p.position.1 + p.velocity.1 * STEP);
            p.rotation = e.follows.map_or(p.rotation + e.spin * STEP, |o| p.velocity.1.atan2(p.velocity.0) + o);
        }
        self.list.retain(|p| p.age < 1.0);
    }

    pub fn count(&self) -> usize {
        self.list.len()
    }

    pub fn draw(&self, camera: &Camera, screen: (f32, f32)) -> Vec<(usize, [Vertex; 6])> {
        let quad = |p: &Particle| {
            let e = &self.effects[p.effect][p.emitter];
            let scale = e.scales.map_or(p.scale, |c| c.value(p.age)[0]);
            let o = e.opacities.map_or(p.opacity, |c| c.value(p.age)[0]).clamp(0.0, 1.0);
            let [r, g, b] = e.colors.map_or(e.color, |c| c.value(p.age));
            // Alpha nul : la particule s'ajoute à l'image.
            let color = [r * o, g * o, b * o, if e.adds { 0.0 } else { o }];
            let (s, c) = p.rotation.sin_cos();
            let corner = |cx: f32, cy: f32| {
                let (x, y) = ((cx - 0.5) * scale * e.shape.0, (cy - 0.5) * scale * e.shape.1);
                let (x, y) = (p.position.0 + x * c - y * s - camera.center.0, p.position.1 + x * s + y * c - camera.center.1);
                Vertex { position: [x * camera.zoom * 2.0 / screen.0, -y * camera.zoom * 2.0 / screen.1], uv: [cx, cy], color, mode: Mode::Plain as u32 }
            };
            let q = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
            (e.image, [q[0], q[1], q[2], q[2], q[1], q[3]])
        };
        self.list.iter().map(quad).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<Item Type="Emitters:CircleEmitter"><Term>0.5</Term><ReleaseQuantity>2</ReleaseQuantity>
        <ReleaseSpeed><Value>0</Value><Variation>0</Variation></ReleaseSpeed><ReleaseScale><Value>35</Value><Variation>10</Variation></ReleaseScale>
        <Radius>50</Radius><Ring>true</Ring><Radiate>false</Radiate><BlendMode>Add</BlendMode><MinimumTriggerPeriod>0.1</MinimumTriggerPeriod>
        <Modifiers><Item Type="ProjectMercury.Modifiers.OpacityInterpolatorModifier"><InitialOpacity>0</InitialOpacity>
        <MiddleOpacity>1</MiddleOpacity><MiddlePosition>0.25</MiddlePosition><FinalOpacity>0</FinalOpacity></Item>
        <Item Type="Modifiers:LinearGravityModifier"><Gravity>0 -600</Gravity></Item></Modifiers></Item>"#;

    #[test]
    fn effet_lu_puis_joue() {
        let doc = Document::parse(XML.replace("Emitters:", "").replace("Modifiers:", "").as_str()).map(|d| emitter(d.root_element(), 0, (64, 32)));
        let e = doc.unwrap();
        assert!(e.adds && e.shape == (1.0, 0.5) && e.gravity == (0.0, -600.0));
        let o = e.opacities.unwrap();
        assert_eq!((o.value(0.0), o.value(0.25), o.value(1.0)), ([0.0], [1.0], [0.0]));
        let mut p = Particles { names: [("feu".to_string(), 0)].into(), effects: vec![vec![e]], list: vec![], dice: Dice::new(3) };
        p.trigger("feu", (1.0, 0.0), None);
        // Sur le bord du cercle de 50 pixels.
        assert!(p.list.iter().all(|q| ((q.position.0 - UNIT).hypot(q.position.1) - 50.0).abs() < 0.01));
        for _ in 0..31 {
            p.update();
        }
        assert_eq!(p.count(), 0);
        // Répété à chaque pas pendant une seconde : dix fois deux particules, une moitié encore en vie.
        for i in 1..=60 {
            p.trigger("feu", (0.0, 0.0), Some(i as f32 * STEP));
            p.update();
        }
        assert!((8..=12).contains(&p.count()), "{}", p.count());
    }
}
