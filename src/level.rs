//! Niveau immobile : les brosses de Content/Levels/<nom>.xml, comme Brushes.DrawBrush
//! avec UseTextureDictionary à false (valeur par défaut) : la texture se répète.
use crate::scene::Vertex;
use crate::tdict::Bounds;
use crate::xnb::Texture;
use roxmltree::{Document, Node};
use std::collections::HashMap;

/// ConvertUnits : pixels par unité du monde (Start.cs).
pub const UNIT: f32 = 24.0;

/// Plans dessinés, du plus lointain au plus proche, avec leur facteur de parallaxe.
/// Les plans d'éclairage (LIGHTMAP, BUMPMAP, FULLBRIGHT) ne sont pas gérés.
const LAYERS: [(&str, f32); 6] =
    [("HORIZON3", 0.3), ("HORIZON2", 0.15), ("HORIZON1", 0.075), ("BACKGROUND", 0.0), ("FOREGROUND", 0.0), ("GAME", 0.0)];

pub struct Brush {
    pub layer: usize,
    pub texture: String,
    /// Centre et taille, en pixels.
    pub position: (f32, f32),
    pub size: (f32, f32),
    pub rotation: f32,
    pub flip_h: bool,
    pub flip_v: bool,
    pub color: [f32; 4],
    /// Étirer la texture une fois au lieu de la répéter.
    pub stretch: bool,
    pub scale: f32,
}

/// Reconstruit la texture d'origine (bords transparents compris) à partir de l'atlas.
pub fn untrim(atlas: &Texture, b: &Bounds) -> Option<Texture> {
    let piece = atlas.crop(b.rect)?;
    let width = (b.original.0 as u32).max(piece.width);
    let height = (b.original.1 as u32).max(piece.height);
    let offset = |original: f32, origin: f32, free: u32| ((original / 2.0 - origin).floor().max(0.0) as u32).min(free);
    let x = offset(b.original.0, b.origin.0, width - piece.width) as usize;
    let y = offset(b.original.1, b.origin.1, height - piece.height) as usize;
    let mut rgba = vec![0; width as usize * height as usize * 4];
    let row = piece.width as usize * 4;
    for (i, line) in piece.rgba.chunks_exact(row.max(4)).enumerate() {
        let start = ((y + i) * width as usize + x) * 4;
        rgba[start..start + row].copy_from_slice(line);
    }
    Some(Texture { width, height, rgba })
}

pub struct Level {
    /// Triées par plan, l'ordre du fichier étant conservé dans un plan.
    pub brushes: Vec<Brush>,
    /// Couleur du niveau, utilisée comme fond.
    pub color: [f32; 4],
    /// Entités ignorées, par type.
    pub skipped: HashMap<String, usize>,
}

fn child<'a>(node: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    node.children().find(|c| c.has_tag_name(name))
}

fn text<'a>(node: Node<'a, 'a>, name: &str) -> Option<&'a str> {
    child(node, name)?.text()
}

fn number(node: Node, name: &str) -> f32 {
    text(node, name).and_then(|t| t.trim().parse().ok()).unwrap_or(0.0)
}

fn rgba(node: Node) -> [f32; 4] {
    ["R", "G", "B", "A"].map(|c| text(node, c).and_then(|t| t.parse::<f32>().ok()).unwrap_or(255.0) / 255.0)
}

/// La section BrushColors de Colors.xml.
pub fn brush_colors(xml: &str) -> Result<HashMap<String, [f32; 4]>, roxmltree::Error> {
    let doc = Document::parse(xml.trim_start_matches('\u{feff}'))?;
    let colors = child(doc.root_element(), "BrushColors");
    Ok(colors
        .into_iter()
        .flat_map(|list| list.children())
        .filter_map(|s| Some((text(s, "Name")?.to_string(), rgba(child(s, "Color")?))))
        .collect())
}

pub fn parse(xml: &str, colors: &HashMap<String, [f32; 4]>) -> Result<Level, roxmltree::Error> {
    let doc = Document::parse(xml.trim_start_matches('\u{feff}'))?;
    let root = doc.root_element();
    let mut brushes = Vec::new();
    let mut skipped = HashMap::new();
    let entities = child(root, "Entities").into_iter().flat_map(|e| e.children());
    for e in entities.filter(|e| e.has_tag_name("Entity")) {
        let kind = e.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type")).unwrap_or("?");
        let flag = |name| text(e, name) == Some("true");
        let layer = text(e, "Layer").and_then(|l| LAYERS.iter().position(|(n, _)| *n == l));
        let mut skip = |what: &str| *skipped.entry(what.to_string()).or_default() += 1;
        if kind != "Brush" {
            skip(kind);
            continue;
        }
        if flag("NonVisible") {
            continue;
        }
        if child(e, "PolygonPoints").is_some() {
            skip("brosse polygonale");
            continue;
        }
        let (Some(layer), Some(texture), Some(position)) = (layer, text(e, "TextureName"), child(e, "Position")) else {
            skip("brosse d'éclairage ou incomplète");
            continue;
        };
        // La couleur nommée l'emporte sur celle enregistrée dans l'entité.
        let color = text(e, "BrushColor")
            .and_then(|name| colors.get(name).copied())
            .or_else(|| child(e, "Color").map(rgba))
            .unwrap_or([1.0; 4]);
        brushes.push(Brush {
            layer,
            texture: texture.replace("Brushes\\", ""),
            position: (number(position, "X") * UNIT, number(position, "Y") * UNIT),
            size: (number(e, "Width") * UNIT, number(e, "Height") * UNIT),
            rotation: number(e, "Rotation"),
            flip_h: flag("FlippedHorizontal"),
            flip_v: flag("FlipVertical"),
            color,
            stretch: flag("Stretch"),
            scale: text(e, "Scale").and_then(|t| t.parse().ok()).filter(|s| *s > 0.0).unwrap_or(1.0),
        });
    }
    brushes.sort_by_key(|b| b.layer);
    let color = child(root, "Color").map(rgba).unwrap_or([0.0, 0.0, 0.0, 1.0]);
    Ok(Level { brushes, color, skipped })
}

pub struct Camera {
    /// Point du monde, en pixels, placé au centre de l'écran.
    pub center: (f32, f32),
    pub zoom: f32,
}

impl Level {
    /// Caméra qui montre tout le plan de jeu et l'avant-plan.
    pub fn fit(&self, textures: &HashMap<String, usize>, screen: (f32, f32)) -> Camera {
        let (mut min, mut max) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        // Les grands aplats _full* masquent les abords : ils fausseraient le cadrage.
        let visible = |b: &&Brush| b.layer >= 4 && !b.texture.starts_with("_full") && textures.contains_key(&b.texture);
        for b in self.brushes.iter().filter(visible) {
            let (s, c) = b.rotation.sin_cos();
            let (hw, hh) = (b.size.0 / 2.0, b.size.1 / 2.0);
            let extent = ((c * hw).abs() + (s * hh).abs(), (s * hw).abs() + (c * hh).abs());
            min = (min.0.min(b.position.0 - extent.0), min.1.min(b.position.1 - extent.1));
            max = (max.0.max(b.position.0 + extent.0), max.1.max(b.position.1 + extent.1));
        }
        if min.0 > max.0 {
            return Camera { center: (0.0, 0.0), zoom: 1.0 };
        }
        let zoom = (screen.0 / (max.0 - min.0).max(1.0)).min(screen.1 / (max.1 - min.1).max(1.0));
        Camera { center: ((min.0 + max.0) / 2.0, (min.1 + max.1) / 2.0), zoom }
    }

    /// Triangles visibles et nombre de brosses dont la texture manque.
    /// `textures` associe chaque nom à un indice de `images`.
    pub fn build(&self, textures: &HashMap<String, usize>, images: &[Texture], camera: &Camera, screen: (f32, f32)) -> (Vec<(usize, [Vertex; 6])>, usize) {
        let mut missing = 0;
        let mut quads = Vec::new();
        for b in &self.brushes {
            let Some(&image) = textures.get(&b.texture) else {
                missing += 1;
                continue;
            };
            let (w, h) = b.size;
            // Coordonnées de texture couvertes : 1 = la texture entière.
            let tiles = if b.stretch {
                (1.0, 1.0)
            } else {
                (w / b.scale / images[image].width as f32, h / b.scale / images[image].height as f32)
            };
            let (s, c) = b.rotation.sin_cos();
            let parallax = 1.0 - LAYERS[b.layer].1;
            // cx et cy valent 0 ou 1 : les quatre coins de la brosse.
            let corner = |cx: f32, cy: f32| {
                let (lx, ly) = ((cx - 0.5) * w, (cy - 0.5) * h);
                let x = b.position.0 + lx * c - ly * s - camera.center.0 * parallax;
                let y = b.position.1 + lx * s + ly * c - camera.center.1 * parallax;
                let u = if b.flip_h { 1.0 - cx } else { cx };
                let v = if b.flip_v { 1.0 - cy } else { cy };
                Vertex {
                    position: [x * camera.zoom * 2.0 / screen.0, -y * camera.zoom * 2.0 / screen.1],
                    uv: [u * tiles.0, v * tiles.1],
                    color: b.color,
                }
            };
            let q = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
            // Hors écran : les quatre coins du même côté.
            let outside = |axis: usize, side: f32| q.iter().all(|v| v.position[axis] * side > 1.0);
            if !(outside(0, 1.0) || outside(0, -1.0) || outside(1, 1.0) || outside(1, -1.0)) {
                quads.push((image, [q[0], q[1], q[2], q[2], q[1], q[3]]));
            }
        }
        (quads, missing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lit_une_brosse_et_compte_le_reste() {
        let xml = r#"<LevelSection xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><Entities>
            <Entity xsi:type="Brush"><Layer>GAME</Layer><Position><X>2</X><Y>-1</Y></Position>
            <Width>4</Width><Height>1</Height><TextureName>Brushes\mur</TextureName><BrushColor>Red</BrushColor></Entity>
            <Entity xsi:type="GameObject"/></Entities></LevelSection>"#;
        let colors = HashMap::from([("Red".to_string(), [1.0, 0.0, 0.0, 1.0])]);
        let level = parse(xml, &colors).unwrap();
        let b = &level.brushes[0];
        assert_eq!((b.texture.as_str(), b.position, b.size), ("mur", (48.0, -24.0), (96.0, 24.0)));
        assert_eq!(b.color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(level.skipped["GameObject"], 1);
    }

    #[test]
    fn restaure_les_bords_rognes() {
        let atlas = Texture { width: 2, height: 1, rgba: vec![1, 2, 3, 4, 5, 6, 7, 8] };
        let bounds = Bounds { rect: [1, 0, 1, 1], origin: (0.0, 0.0), original: (3.0, 1.0) };
        let t = untrim(&atlas, &bounds).unwrap();
        assert_eq!((t.width, t.height), (3, 1));
        assert_eq!(t.rgba, [0, 0, 0, 0, 5, 6, 7, 8, 0, 0, 0, 0]);
    }
}
