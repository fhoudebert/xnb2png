//! Interface de combat : barres, cases d'armes, listes et boucliers
//! (ApotheonGame : PrepareHud, DrawHealthBar, DrawInventory, DrawInventoryBar, DrawShield).
use crate::character::find;
use crate::combat::{Cover, Fighter, Guard, RECHARGE_MAX};
use crate::crowd::Bar;
use crate::font::{self, Font};
use crate::inventory::{Inventory, Potion, Stack, Tab};
use crate::langue::{phrase, tr};
use crate::level::Camera;
use crate::scene::{Mode, Vertex};
use crate::trade::{Article, Catalog, Desk, Offer, Panel, Purse, DAMAGE};
use crate::tdict::{self, TextureDictionary};
use crate::xnb::{self, Texture};
use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::Path;

pub type Quad = (usize, [Vertex; 6]);

/// GameConfig.HudOffset.
const MARGIN: f32 = 15.0;
const WHITE: [f32; 4] = [1.0; 4];
/// Case dont l'arme n'est pas en main.
const DIM: [f32; 4] = [0.25, 0.25, 0.25, 1.0];

fn alpha(a: f32) -> [f32; 4] {
    [a; 4]
}

/// Coupe un texte aux mots. Ses retours à la ligne, faits pour une autre largeur, ne comptent que
/// devant une ligne de liste (« -Grants... »).
pub fn wrap(text: &str, width: f32, font: &Font) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut paragraphs: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim) {
        match paragraphs.last_mut().filter(|_| !line.starts_with('-')) {
            Some(last) => *last += &format!(" {line}"),
            None => paragraphs.push(line.to_string()),
        }
    }
    for paragraph in &paragraphs {
        let mut line = String::new();
        // Une espace insécable ne se coupe pas.
        for word in paragraph.split([' ', '\t']).filter(|w| !w.is_empty()) {
            let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if font.width(&longer) > width && !line.is_empty() {
                out.push(std::mem::replace(&mut line, word.to_string()));
            } else {
                line = longer;
            }
        }
        out.push(line);
    }
    out
}

struct Sheet {
    dict: TextureDictionary,
    image: usize,
    size: (f32, f32),
}

pub struct Hud {
    sheet: Sheet,
    /// UI/Hud/ui-itembox-fill : fond des listes.
    fill: Option<usize>,
    /// UI/neardeath : bords de l'écran quand la santé est basse.
    near_death: Option<usize>,
    /// TimesNewRoman 12 et 16.
    small: Option<(Font, usize)>,
    medium: Option<(Font, usize)>,
}

/// Viseur de la souris.
#[derive(Clone, Copy, PartialEq)]
pub enum Pointer {
    Melee,
    Ranged,
    Menu,
}

/// Les listes restent affichées un moment après un changement, puis s'effacent.
#[derive(Clone, Copy, Default)]
pub struct Fades {
    pub weapons: f32,
    pub shields: f32,
    /// Bourse.
    pub coins: f32,
}

impl Fades {
    /// Un pas de 1/60 s.
    pub fn update(&mut self) {
        self.weapons = (self.weapons - 0.02).max(0.0);
        self.shields = (self.shields - 0.02).max(0.0);
        self.coins = (self.coins - 0.02).max(0.0);
    }
}

/// Ajoute une texture de Content/UI ou Content/Fonts et renvoie son indice.
fn texture(content: &Path, name: &str, textures: &mut Vec<Texture>) -> Option<usize> {
    let data = fs::read(find(content, name)?).ok()?;
    textures.push(xnb::read_texture(&data).map_err(|e| eprintln!("{name} : {e}")).ok()?);
    Some(textures.len() - 1)
}

/// Charge une police de Content/Fonts.
pub fn load_font(content: &Path, name: &str, textures: &mut Vec<Texture>) -> Option<(Font, usize)> {
    let data = fs::read(find(content, name)?).ok()?;
    let (font, texture) = font::read(&data).map_err(|e| eprintln!("{name} : {e}")).ok()?;
    textures.push(texture);
    Some((font, textures.len() - 1))
}

/// Ce qu'on dessine et où : tailles en pixels d'écran.
struct Painter<'h> {
    hud: &'h Hud,
    screen: (f32, f32),
    quads: Vec<Quad>,
}

impl Painter<'_> {
    /// Rectangle [x, y, largeur, hauteur] tourné autour de son centre.
    fn quad(&mut self, image: usize, [x, y, w, h]: [f32; 4], [u, v, uw, vh]: [f32; 4], rotation: f32, color: [f32; 4]) {
        let (s, c) = rotation.sin_cos();
        let (mx, my) = (x + w / 2.0, y + h / 2.0);
        let corner = |cx: f32, cy: f32| {
            let (lx, ly) = ((cx - 0.5) * w, (cy - 0.5) * h);
            let (px, py) = (mx + lx * c - ly * s, my + lx * s + ly * c);
            Vertex {
                position: [px / self.screen.0 * 2.0 - 1.0, 1.0 - py / self.screen.1 * 2.0],
                uv: [u + uw * cx, v + vh * cy],
                color,
                mode: Mode::Hud as u32,
            }
        };
        let q = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
        self.quads.push((image, [q[0], q[1], q[2], q[2], q[1], q[3]]));
    }

    fn size(&self, name: &str) -> (f32, f32) {
        self.hud.sheet.dict.entries.get(name).map_or((0.0, 0.0), |b| (b.rect[2] as f32, b.rect[3] as f32))
    }

    /// Découpe `part` (fraction [u, v, largeur, hauteur]) de l'image nommée, étirée sur `at`.
    fn part(&mut self, name: &str, at: [f32; 4], part: [f32; 4], color: [f32; 4]) {
        let sheet = &self.hud.sheet;
        let Some(b) = sheet.dict.entries.get(name) else { return };
        let [x, y, w, h] = b.rect.map(|v| v as f32);
        let uv = [(x + part[0] * w) / sheet.size.0, (y + part[1] * h) / sheet.size.1, part[2] * w / sheet.size.0, part[3] * h / sheet.size.1];
        self.quad(sheet.image, at, uv, 0.0, color);
    }

    fn stretched(&mut self, name: &str, at: [f32; 4], color: [f32; 4]) {
        self.part(name, at, [0.0, 0.0, 1.0, 1.0], color);
    }

    fn sprite(&mut self, name: &str, x: f32, y: f32, color: [f32; 4]) {
        let (w, h) = self.size(name);
        self.stretched(name, [x, y, w, h], color);
    }

    fn text(&mut self, font: &Option<(Font, usize)>, text: &str, x: f32, y: f32, color: [f32; 4]) {
        if let Some((font, image)) = font {
            self.quads.extend(font.write(text, (x.round(), y.round()), self.screen, 1.0, *image, color, Mode::Hud));
        }
    }

    /// DrawHealthBar : une unité de valeur par pixel. `ghost` : part qui se régénère seule.
    fn bar(&mut self, fill: &str, (x, y): (f32, f32), max: f32, value: f32, ghost: f32, number: bool) {
        let hud = self.hud;
        let width = max.max(value).floor();
        let (end, height) = self.size("life-bar-box-end");
        self.stretched("life-bar-box", [x, y, width, height], WHITE);
        self.stretched("life-bar-box-end", [x - end, y, end, height], WHITE);
        self.part("life-bar-box-end", [x + width, y, end, height], [1.0, 0.0, -1.0, 1.0], WHITE);
        if ghost > 0.0 {
            self.stretched(fill, [x, y, ghost, height], alpha(0.5));
        }
        self.stretched(fill, [x, y, value.max(0.0).floor(), height], WHITE);
        if number {
            let (value, max) = (value.max(0.0) as i32, max as i32);
            let text = if value > max { format!("{value}/{max}") } else { value.to_string() };
            // Petite police sur un petit écran (ScreenScale < 0,9).
            let font = if self.screen.0 < 1728.0 { &hud.small } else { &hud.medium };
            self.text(font, &text, x + 3.0, y + 8.0, WHITE);
        }
    }

    /// DrawInventoryItem : icône, fissures, nombre et solidité.
    fn item(&mut self, x: f32, y: f32, stack: &Stack, color: [f32; 4]) {
        self.icon(x, y, stack, color, 1.0);
        let whole = stack.wholeness();
        self.stretched("ui-strengthbar", [x - 6.0, y + 60.0, (64.0 * whole).floor(), 4.0], alpha(0.5));
    }

    fn icon(&mut self, x: f32, y: f32, stack: &Stack, color: [f32; 4], count_alpha: f32) {
        self.sprite(&stack.ware.icon, x, y, color);
        let worn = 0.75 - stack.wholeness();
        if worn > 0.0 {
            self.sprite("inv-cracking", x, y, color.map(|c| c * worn * 1.2));
        }
        if stack.count() > 1 {
            self.count(x, y, stack.count(), count_alpha);
        }
    }

    fn count(&mut self, x: f32, y: f32, n: usize, count_alpha: f32) {
        let hud = self.hud;
        let (w, h) = self.size("ui-ammocount");
        self.sprite("ui-ammocount", x + 50.0 - w, y + 50.0 - h, alpha(count_alpha));
        let text = n.to_string();
        let width = hud.small.as_ref().map_or(0.0, |(f, _)| f.width(&text));
        let line = hud.small.as_ref().map_or(0.0, |(f, _)| f.line);
        self.text(&hud.small, &text, x + 45.0 - width, y + 52.0 - line, alpha(count_alpha));
    }

    /// Case avec son onglet et la touche qui la sert.
    fn slot(&mut self, block: &str, key: &str, x: f32, y: f32, key_at: f32, stack: &Stack, color: [f32; 4]) {
        let hud = self.hud;
        self.sprite(block, x - 10.0, y - 57.5, color);
        self.text(&hud.small, key, x + key_at, y - 50.0, [0.0, 0.0, 0.0, 1.0]);
        self.item(x, y, stack, color);
    }

    /// DrawInventoryBar : la liste, centrée sur l'objet choisi.
    fn list(&mut self, head: &str, x: f32, y: f32, (stacks, at): (Vec<&Stack>, usize), opacity: f32) {
        let hud = self.hud;
        let (w, h) = self.size(head);
        self.stretched(head, [x, y - h, w, h], alpha(opacity));
        if let Some(fill) = hud.fill {
            self.quad(fill, [x, y, 70.0, 450.0], [0.0, 0.0, 1.0, 1.0], 0.0, alpha(opacity));
        }
        let (_, cap) = self.size("ui-itembox-cap");
        self.sprite("ui-itembox-cap", x, y + 460.0 - cap, alpha(opacity));
        for (i, stack) in stacks.iter().enumerate() {
            let row = i as f32 - at as f32;
            // Les poings du bouclier ne se montrent plus dès qu'il y a le choix.
            let hidden = stack.ware.hands && stack.ware.tab == Tab::Shield && stacks.len() > 2;
            if row.abs() > 4.0 || hidden {
                continue;
            }
            let (ix, iy) = (x + 10.0, y + 200.0 - 50.0 * row);
            let chosen = i == at;
            self.icon(ix, iy, stack, alpha(if chosen { opacity } else { opacity * 0.35 }), opacity);
            if chosen && !stack.ware.hands {
                let mut name = tr(if stack.count() > 1 { &stack.ware.plural } else { &stack.ware.name }).to_string();
                if stack.ware.tab == Tab::Shield {
                    name += &format!(" {}/{}", stack.strengths[0] as i32, stack.ware.strength);
                }
                let width = hud.medium.as_ref().map_or(0.0, |(f, _)| f.width(&name));
                let tx = if x > 400.0 { ix - 10.0 - width } else { ix + 60.0 };
                self.label(&name, tx, iy + 20.0, width, opacity);
            }
        }
    }

    /// ScreenManager.DrawBorder.
    fn frame(&mut self, [x, y, w, h]: [f32; 4]) {
        self.stretched("ui-strengthbar", [x - 5.0, y - 5.0, w + 10.0, h + 10.0], WHITE);
        let (_, edge) = self.size("ui-border-fill");
        self.stretched("ui-border-fill", [x - 5.0, y + h, w + 10.0, edge], WHITE);
        self.part("ui-border-fill", [x - 5.0, y - edge, w + 10.0, edge], [0.0, 1.0, 1.0, -1.0], WHITE);
        let (side, _) = self.size("ui-border-fill-side");
        self.stretched("ui-border-fill-side", [x - side, y - 5.0, side, h + 10.0], WHITE);
        self.part("ui-border-fill-side", [x + w, y - 5.0, side, h + 10.0], [1.0, 0.0, -1.0, 1.0], WHITE);
        let (cw, ch) = self.size("ui-border-cap");
        self.part("ui-border-cap", [x - cw, y - ch, cw, ch], [0.0, 0.0, 1.0, 1.0], WHITE);
        self.part("ui-border-cap", [x + w, y - ch, cw, ch], [1.0, 0.0, -1.0, 1.0], WHITE);
        self.part("ui-border-cap", [x - cw, y + h, cw, ch], [0.0, 1.0, 1.0, -1.0], WHITE);
        self.sprite("ui-border-cap-bottom", x + w, y + h, WHITE);
    }

    /// DrawGameText : texte sur un bandeau sombre.
    fn label(&mut self, text: &str, x: f32, y: f32, width: f32, opacity: f32) {
        let hud = self.hud;
        let Some((font, _)) = &hud.medium else { return };
        let dark = [0.0, 0.0, 0.0, opacity.min(0.65)];
        let line = font.line;
        // Le centre de « menu-fill » n'existe pas : un bout de case noire en tient lieu.
        self.part("ui-itembox-cap", [x - 3.0, y, width + 6.0, line], [0.3, 0.1, 0.3, 0.3], dark);
        self.text(&hud.medium, text, x, y + 2.0, alpha(opacity));
    }
}

impl Hud {
    pub fn load(content: &Path, textures: &mut Vec<Texture>) -> Result<Self, Box<dyn Error>> {
        let path = find(content, "packed_UI_dict.xnb").ok_or("packed_UI_dict.xnb introuvable")?;
        let dict = tdict::read(&fs::read(path)?)?;
        let image = texture(content, &format!("{}.xnb", dict.atlas), textures).ok_or("atlas de l'interface introuvable")?;
        let size = (textures[image].width as f32, textures[image].height as f32);
        Ok(Hud {
            sheet: Sheet { dict, image, size },
            fill: texture(content, "UI/Hud/ui-itembox-fill.xnb", textures),
            near_death: texture(content, "UI/neardeath.xnb", textures),
            small: load_font(content, "Fonts/TimesNewRoman_12.xnb", textures),
            medium: load_font(content, "Fonts/TimesNewRoman_16.xnb", textures),
        })
    }

    /// Interface fixe du joueur.
    pub fn draw(&self, fighter: &Fighter, bag: &Inventory, purse: &Purse, keys: &[String; 5], fades: Fades, screen: (f32, f32)) -> Vec<Quad> {
        let mut p = Painter { hud: self, screen, quads: vec![] };
        if let (Some(image), true) = (self.near_death, fighter.health < RECHARGE_MAX) {
            // L'effet s'estompe en 4 s, sauf à l'article de la mort.
            let recent = (4.0 - (fighter.time - fighter.last_hit)) / 4.0;
            let strength = if !fighter.alive() || fighter.health < 5.0 { 1.0 } else { (1.0 - fighter.health / RECHARGE_MAX) * recent };
            if strength > 0.0 {
                p.quad(image, [0.0, 0.0, screen.0, screen.1], [0.0, 0.0, 1.0, 1.0], 0.0, alpha(strength));
            }
        }
        // ScreenScale.
        let scale = screen.0 / 1920.0;
        let (_, height) = p.size("life-bar-box");
        let y = (screen.1 - height - MARGIN).floor();
        let max = fighter.max_health;
        let (end, _) = p.size("life-bar-box-end");
        let armored = fighter.armor > 1.0 || fighter.max_armor > 1.0;
        let plates = fighter.max_armor.max(fighter.armor);
        // Les deux barres, santé puis armure, restent centrées ensemble.
        let x = (screen.0 / 2.0 - max.max(fighter.health) / 2.0 - if armored { (plates + end) / 2.0 } else { 0.0 }).floor();
        p.bar("life-bar", (x, y), max, fighter.health, RECHARGE_MAX.min(max), true);
        if armored {
            let at = x + max.max(fighter.health).floor() + end * 2.0 - 4.0;
            p.bar("armor-bar", (at, y), fighter.max_armor, fighter.armor, 0.0, true);
        }
        p.bar("stamina-bar", ((150.0 + 150.0 * scale + MARGIN).floor(), y), 100.0, fighter.stamina * 100.0, 0.0, false);
        self.nectars(&mut p, bag, x, y);
        self.potions(&mut p, fighter, screen);
        if fades.coins > 0.0 {
            self.coins(&mut p, purse, fades.coins.min(1.0), screen);
        }

        let row = (screen.1 - 70.0 - MARGIN).floor();
        let shield_x = (MARGIN + 120.0 * scale).floor();
        // Serré sur un petit écran, comme dans le jeu : une case tous les 80 pixels.
        let weapon_x = (screen.0 - MARGIN - 300.0 - 100.0 * scale).floor();
        for (i, (tab, block)) in [(Tab::Weapon, "ui-swordblock"), (Tab::Arrows, "ui-bowblock"), (Tab::Bombs, "ui-trapblock"), (Tab::Item, "ui-potionblock")].into_iter().enumerate() {
            if let Some(stack) = bag.shown(tab) {
                let color = if tab == bag.current() { WHITE } else { DIM };
                p.slot(block, &keys[i], weapon_x + 80.0 * i as f32, row, 0.0, stack, color);
            }
        }
        if fades.weapons > 0.0 {
            let (head, column) = match bag.current() {
                Tab::Arrows => ("ui-bowbox", 1.0),
                Tab::Bombs => ("ui-trapbox", 2.0),
                Tab::Item => ("ui-potionbox", 3.0),
                _ => ("ui-swordbox", 0.0),
            };
            p.list(head, weapon_x - 10.0 + 80.0 * column, row - 400.0, bag.tab(bag.current()), fades.weapons.min(1.0));
        }
        p.slot("ui-shieldblock", &keys[4], shield_x, row, 37.0, bag.shield(), WHITE);
        if fades.shields > 0.0 {
            p.list("ui-shieldbox", shield_x - 10.0, row - 400.0, bag.tab(Tab::Shield), fades.shields.min(1.0));
        }
        p.quads
    }

    /// TopBoxes.Draw : la santé des dieux et des chefs, l'une sous l'autre.
    pub fn champions(&self, list: &[(&str, f32)], screen: (f32, f32)) -> Vec<Quad> {
        let mut p = Painter { hud: self, screen, quads: vec![] };
        let (_, height) = p.size("life-bar-box");
        let width = (screen.0 * 0.6).min(600.0);
        for (i, (name, part)) in list.iter().enumerate() {
            let name = tr(name);
            let (x, y) = (((screen.0 - width) / 2.0).floor(), MARGIN + (i as f32 * (height * 1.25 + 24.0)).floor());
            p.bar("life-bar", (x, y), width, width * part, 0.0, false);
            let wide = self.medium.as_ref().map_or(0.0, |(f, _)| f.width(name));
            p.text(&self.medium, name, (screen.0 - wide) / 2.0, y + height + 2.0, WHITE);
        }
        p.quads
    }

    /// DrawCoinBox.
    fn coins(&self, p: &mut Painter, purse: &Purse, opacity: f32, screen: (f32, f32)) {
        let (x, y) = ((screen.0 * 0.72).floor(), MARGIN * 2.0);
        let text = purse.coins.to_string();
        let width = self.medium.as_ref().map_or(0.0, |(f, _)| f.width(&text)).ceil();
        let (w, h) = p.size("ui-coinbox");
        p.sprite("ui-coinbox", x, y, alpha(opacity));
        p.stretched("ui-coinbox-fill", [x + w, y, width + 3.0, h], alpha(opacity));
        p.text(&self.medium, &text, x + w, y + 9.0, alpha(opacity));
        p.sprite("ui-coinbox-cap", x + w + width, y, alpha(opacity));
    }

    /// Fioles en cours, avec une barre qui se vide (trente secondes pour une pleine).
    fn potions(&self, p: &mut Painter, fighter: &Fighter, screen: (f32, f32)) {
        let icons = [(Potion::Power, "inv-potion-power"), (Potion::Dexterity, "inv-potion-dexterity"), (Potion::Ward, "inv-potion-shield")];
        for (i, (left, icon)) in icons.iter().map(|(k, icon)| (fighter.left(*k), icon)).filter(|(left, _)| *left > 0.0).enumerate() {
            let (x, y) = (MARGIN * 2.0 + 70.0 * i as f32, screen.1 - 260.0);
            p.sprite(icon, x, y, alpha(if left < 4.0 && left % 0.5 < 0.25 { 0.4 } else { 1.0 }));
            p.stretched("ui-strengthbar", [x, y + 54.0, (50.0 * (left / 30.0).min(1.0)).floor(), 4.0], alpha(0.7));
        }
    }

    /// AddConsoleText : un message au-dessus de la barre de vie.
    pub fn note(&self, text: &str, opacity: f32, screen: (f32, f32)) -> Vec<Quad> {
        let mut p = Painter { hud: self, screen, quads: vec![] };
        let Some((font, _)) = &self.medium else { return vec![] };
        // Un billet prend plusieurs lignes : elles montent.
        let lines = wrap(text, (screen.0 * 0.6).min(900.0), font);
        for (i, line) in lines.iter().rev().enumerate() {
            let width = font.width(line);
            p.label(line, ((screen.0 - width) / 2.0).round(), screen.1 - 150.0 - font.line * i as f32, width, opacity);
        }
        p.quads
    }

    /// Haut et pas des réponses proposées pendant un dialogue.
    fn answers(&self, count: usize, screen: (f32, f32)) -> (f32, f32) {
        let step = self.medium.as_ref().map_or(20.0, |(f, _)| f.line) + 10.0;
        (screen.1 - 200.0 - step * count as f32, step)
    }

    /// Réponses entre lesquelles choisir.
    pub fn choices(&self, list: &[(String, String)], chosen: usize, screen: (f32, f32)) -> Vec<Quad> {
        let mut p = Painter { hud: self, screen, quads: vec![] };
        let Some((font, _)) = &self.medium else { return vec![] };
        let (top, step) = self.answers(list.len(), screen);
        for (i, (_, text)) in list.iter().enumerate() {
            let text = format!("{}. {}", i + 1, tr(text));
            let width = font.width(&text);
            p.label(&text, ((screen.0 - width) / 2.0).round(), top + step * i as f32, width, if i == chosen { 1.0 } else { 0.55 });
        }
        p.quads
    }

    /// Flèches qui montrent des objectifs sur une carte, pointe en bas.
    pub fn pointers(&self, marks: &[(f32, f32)], scale: f32, screen: (f32, f32)) -> Vec<Quad> {
        let mut p = Painter { hud: self, screen, quads: vec![] };
        let (w, h) = p.size("ui-objective-arrow");
        for (x, y) in marks {
            // FlipVertically.
            p.stretched("ui-objective-arrow", [x - w * scale / 2.0, *y, w * scale, -h * scale], WHITE);
        }
        p.quads
    }

    /// Réponse que désigne la souris.
    pub fn choice_at(&self, count: usize, pointer: (f32, f32), screen: (f32, f32)) -> Option<usize> {
        let (top, step) = self.answers(count, screen);
        let row = ((pointer.1 - top) / step).floor();
        ((pointer.0 - screen.0 / 2.0).abs() < 400.0 && row >= 0.0 && row < count as f32).then_some(row as usize)
    }

    /// Objectifs en cours, en haut à gauche.
    pub fn objectives(&self, list: &[(&str, bool)], screen: (f32, f32)) -> Vec<Quad> {
        let mut p = Painter { hud: self, screen, quads: vec![] };
        let Some((font, _)) = &self.medium else { return vec![] };
        for (i, (text, done)) in list.iter().enumerate() {
            let text = format!("{} {}", if *done { "x" } else { "-" }, tr(text));
            p.label(&text, MARGIN * 2.0, MARGIN * 2.0 + (font.line + 4.0) * i as f32, font.width(&text), if *done { 0.5 } else { 1.0 });
        }
        p.quads
    }

    /// Curseur centré sur `at` (pixels d'écran).
    pub fn pointer(&self, kind: Pointer, at: (f32, f32), screen: (f32, f32)) -> Vec<Quad> {
        let mut p = Painter { hud: self, screen, quads: vec![] };
        let name = match kind {
            Pointer::Melee => "crosshair-melee",
            Pointer::Ranged => "crosshair-ranged",
            Pointer::Menu => "menu",
        };
        let (w, h) = p.size(name);
        p.sprite(name, (at.0 - w / 2.0).round(), (at.1 - h / 2.0).round(), WHITE);
        p.quads
    }

    /// Coin haut-gauche des icônes d'une liste ouverte.
    fn panel_origin(panel: &Panel, screen: (f32, f32)) -> (f32, f32) {
        ((screen.0 / 2.0 - 25.0).floor(), (screen.1 / 2.0 - 25.0 * panel.rows().len() as f32).floor())
    }

    /// Ligne de la liste que désigne la souris.
    pub fn row_at(panel: &Panel, at: (f32, f32), screen: (f32, f32)) -> Option<usize> {
        let (x, y) = Self::panel_origin(panel, screen);
        let row = ((at.1 - y) / 50.0).floor();
        ((x..x + 50.0).contains(&at.0) && row >= 0.0 && (row as usize) < panel.rows().len()).then(|| panel.top + row as usize)
    }

    /// DrawItemSelect et CraftScreen.Draw : la liste au centre, la fiche de l'objet choisi à droite.
    pub fn panel(&self, panel: &Panel, title: &str, help: &str, catalog: &Catalog, bag: &Inventory, purse: &Purse, screen: (f32, f32)) -> Vec<Quad> {
        let mut p = Painter { hud: self, screen, quads: vec![] };
        // Un quart de gris transparent : « menu-fill » n'a pas de centre, comme pour les bandeaux.
        p.part("ui-itembox-cap", [0.0, 0.0, screen.0, screen.1], [0.3, 0.1, 0.3, 0.3], [0.0, 0.0, 0.0, 0.5]);
        let center = |p: &mut Painter, text: &str, y: f32| {
            let width = self.medium.as_ref().map_or(0.0, |(f, _)| f.width(text));
            p.label(text, ((screen.0 - width) / 2.0).round(), y, width, 1.0);
        };
        center(&mut p, help, screen.1 - 115.0);
        if panel.desk == Desk::Journal && panel.offers.is_empty() {
            // Rien que des objectifs.
            return p.quads;
        }
        let (x, y) = Self::panel_origin(panel, screen);
        let rows = panel.rows();
        let tall = 50.0 * rows.len().max(1) as f32;
        let (w, h) = p.size("ui-miscbox");
        p.stretched("ui-miscbox", [x - 10.0, y - h, w, h], WHITE);
        if let Some(fill) = self.fill {
            p.quad(fill, [x - 10.0, y, 70.0, tall], [0.0, 0.0, 1.0, tall / 50.0], 0.0, WHITE);
        }
        let (_, cap) = p.size("ui-itembox-cap");
        p.sprite("ui-itembox-cap", x - 10.0, y + tall - cap + 10.0, WHITE);
        let (_, arrow) = p.size("ui-arrow");
        if rows.start > 0 {
            p.part("ui-arrow", [x - 10.0, y - h - arrow, 50.0, arrow], [0.0, 1.0, 1.0, -1.0], WHITE);
        }
        if rows.end < panel.offers.len() {
            p.sprite("ui-arrow", x - 10.0, y + tall + 12.0, WHITE);
        }
        center(&mut p, title, (y - h - 70.0).max(60.0));
        for (row, i) in rows.enumerate() {
            let offer = &panel.offers[i];
            let Some(article) = catalog.get(&offer.classfile) else { continue };
            let (iy, chosen) = (y + 50.0 * row as f32, i == panel.at);
            let shade = match (panel.open(offer, catalog, bag, purse), chosen) {
                (false, _) => 0.2,
                (true, true) => 1.0,
                (true, false) => 0.6,
            };
            p.sprite(if offer.recipe { &article.recipe_icon } else { &article.icon }, x, iy, alpha(shade));
            if let Some(n) = offer.amount.filter(|n| *n > 1) {
                p.count(x, iy, n, 1.0);
            }
            if chosen && panel.flash > 0.0 {
                p.stretched("ui-strengthbar", [x, iy, 50.0, 50.0], alpha(panel.flash));
            }
            if chosen {
                self.sheet(&mut p, panel, offer, article, catalog, bag, (x + 80.0, iy + 15.0));
            }
        }
        if panel.desk == Desk::Craft {
            self.ingredients(&mut p, bag, screen);
        }
        p.quads
    }

    /// DrawItemInfo : cadre clair, texte noir, prix en haut à droite.
    fn sheet(&self, p: &mut Painter, panel: &Panel, offer: &Offer, article: &Article, catalog: &Catalog, bag: &Inventory, (x, y): (f32, f32)) {
        let Some((font, _)) = &self.medium else { return };
        let mut title = tr(&article.name).to_string();
        if article.ware.plate.is_some() && panel.desk == Desk::Buy {
            title = phrase("Upgrade to {}", &[&title]);
        }
        if offer.recipe {
            title = phrase("{} Recipe", &[&title]);
        } else if let Some(n) = offer.amount.filter(|n| *n > 1 && panel.desk == Desk::Sell) {
            title = format!("{n} {}", tr(&article.plural));
        }
        let width = 440.0_f32.min(p.screen.0 - x - 25.0);
        let mut lines = vec![title, String::new()];
        lines.extend(wrap(tr(&article.info), width, font));
        // « -20 damage (Blade Level 1) ».
        let lesson = article.skill.and_then(|s| bag.lesson(s));
        lines.extend(article.facts.iter().map(|(pattern, values)| {
            let fact = phrase(pattern, &values.iter().map(String::as_str).collect::<Vec<_>>());
            match lesson.filter(|_| *pattern == DAMAGE) {
                Some(l) => phrase("{} +{}% ({} Level {})", &[&fact, &(l.damage * 100.0).round().to_string(), &format!("{:?}", l.skill), &l.level.to_string()]),
                None => fact,
            }
        }));
        if article.unported {
            lines.push(tr("(effect not ported yet)").to_string());
        }
        let needs = if panel.desk == Desk::Craft { &article.needs[..] } else { &[] };
        if !needs.is_empty() {
            lines.push(String::new());
            let named = needs.iter().map(|(c, n)| {
                let name = catalog.get(c).map_or(c.as_str(), |a| if *n > 1 { &a.plural } else { &a.name });
                format!("{n} {} ({})", tr(name), bag.count(c))
            });
            lines.extend(wrap(&phrase("Ingredients: {}", &[&named.collect::<Vec<_>>().join(", ")]), width, font));
        }
        let size = (width, font.line * lines.len() as f32 + 10.0);
        // Le cadre reste à l'écran, même en bas d'une longue liste.
        let y = y.min(p.screen.1 - size.1 - 110.0).max(20.0).round();
        p.frame([x, y, size.0, size.1]);
        let black = [0.0, 0.0, 0.0, 1.0];
        for (i, line) in lines.iter().enumerate() {
            p.text(&self.medium, line, x + 2.0, y + 5.0 + font.line * i as f32, black);
        }
        let price = match (panel.desk, article.resale) {
            (Desk::Buy, _) => phrase("Cost: {}", &[&(if offer.recipe { article.recipe_price } else { article.price }).to_string()]),
            (Desk::Sell, Some(price)) => phrase("Sell Price: {}", &[&price.to_string()]),
            _ => return,
        };
        p.text(&self.medium, &price, x + size.0 - font.width(&price) - 2.0, y + 5.0, black);
    }

    /// DrawIngredientsBar : les ingrédients possédés, à gauche.
    fn ingredients(&self, p: &mut Painter, bag: &Inventory, screen: (f32, f32)) {
        let (x, top) = (MARGIN * 2.0, (screen.1 / 2.0 - 200.0).floor());
        let (w, h) = p.size("ui-miscbox");
        p.stretched("ui-miscbox", [x, top - h, w, h], WHITE);
        if let Some(fill) = self.fill {
            p.quad(fill, [x, top, 70.0, 350.0], [0.0, 0.0, 1.0, 1.0], 0.0, WHITE);
        }
        let (_, cap) = p.size("ui-itembox-cap");
        p.sprite("ui-itembox-cap", x, top + 360.0 - cap, WHITE);
        let held = bag.stacks.iter().filter(|s| s.ware.classfile.starts_with("Ingredients/"));
        for (i, stack) in held.take(7).enumerate() {
            p.icon(x + 10.0, top + 50.0 * i as f32, stack, WHITE, 1.0);
        }
    }

    /// Nectars de soin au-dessus de la barre de vie, avec leur touche.
    fn nectars(&self, p: &mut Painter, bag: &Inventory, x: f32, y: f32) {
        let Some((i, _)) = bag.nectar() else { return };
        let count = bag.stacks[i].count();
        let (end, _) = p.size("life-bar-box-end");
        let (w, h) = p.size("ui-hppotionbox");
        let (step, _) = p.size("ui-hppotion");
        let (cap, _) = p.size("ui-hppotionbox-cap");
        let (left, top) = (x - end, y - h);
        let shown = count.min(5) as f32;
        p.sprite("ui-hppotionbox", left, top, WHITE);
        let start = left + w / 2.0;
        p.stretched("ui-hppotionbox-fill", [start, top, step * shown, h], WHITE);
        p.stretched("ui-hppotionbox-cap", [start + step * shown, top, cap, h], WHITE);
        p.text(&self.medium, "F", start - 17.0, top + 2.5, [0.0, 0.0, 0.0, 1.0]);
        for n in 0..count.min(10) {
            let name = if n >= 5 { "ui-hppotion-double" } else { "ui-hppotion" };
            p.sprite(name, start + (n % 5) as f32 * step, top + 5.0, WHITE);
        }
    }

    /// Trajet prévu d'un trait, en pointillé qui s'efface. Le jeu montre la visée à la souris.
    pub fn trajectory(&self, points: &[(f32, f32)], camera: &Camera, screen: (f32, f32)) -> Vec<Quad> {
        let mut p = Painter { hud: self, screen, quads: vec![] };
        let side = (5.0 * camera.zoom).max(3.0);
        for (i, (x, y)) in points.iter().enumerate() {
            let (x, y) = ((x - camera.center.0) * camera.zoom + screen.0 / 2.0, (y - camera.center.1) * camera.zoom + screen.1 / 2.0);
            p.stretched("ui-strengthbar", [x - side / 2.0, y - side / 2.0, side, side], alpha(0.8 * (1.0 - i as f32 / points.len() as f32)));
        }
        p.quads
    }

    /// Ce qui suit les personnages : barres de vie des adversaires et boucliers levés.
    pub fn world(&self, bars: &[Bar], shields: &[((f32, f32), bool, Guard)], colors: &HashMap<&str, [f32; 3]>, camera: &Camera, screen: (f32, f32)) -> Vec<Quad> {
        let mut p = Painter { hud: self, screen, quads: vec![] };
        let zoom = camera.zoom;
        let place = |(x, y): (f32, f32)| ((x - camera.center.0) * zoom + screen.0 / 2.0, (y - camera.center.1) * zoom + screen.1 / 2.0);
        for &((x, y), left, guard) in shields {
            let (outline, cracked, inner, share) = match guard.cover {
                Cover::Small => ("shieldsmall", "shieldsmall-cracked", "shieldsmall-inner", 0.3),
                Cover::Medium => ("shieldmed", "shieldmed-cracked", "shieldmed-inner", 0.6),
                Cover::Large => ("shield", "shield-cracked", "shield-in", 0.8),
            };
            let (w, h) = p.size(outline);
            let (cx, cy) = place((x, y));
            // La couleur pleine rétrécit avec la solidité ; dessous, les fissures.
            let left_over = (guard.strength / guard.full.max(1.0)).clamp(0.0, 1.0) * share;
            let green = colors.get("Green").map_or(WHITE, |c| [c[0], c[1], c[2], 1.0]);
            let pieces = [(outline, 1.0, WHITE), (cracked, 1.0, green), (inner, left_over, green)];
            for (name, share, color) in pieces {
                let (w, h) = (w * zoom, h * zoom * share);
                let uv = if left { [1.0, (1.0 - share) / 2.0, -1.0, share] } else { [0.0, (1.0 - share) / 2.0, 1.0, share] };
                p.part(name, [cx - w / 2.0, cy - h / 2.0, w, h], uv, color);
            }
        }
        for bar in bars {
            let (w, h) = p.size("hpbar-small");
            let (bw, bh) = p.size("hpbar-small-box");
            let (x, y) = place((bar.position.0, bar.position.1 + bar.below));
            let (x, y) = (x - w * zoom / 2.0, y + (23.0 - h / 2.0) * zoom);
            let inset = ((bw - w) / 2.0 * zoom, (bh - h) / 2.0 * zoom);
            p.stretched("hpbar-small-box", [x - inset.0, y - inset.1, bw * zoom, bh * zoom], alpha(bar.alpha));
            p.part("hpbar-small", [x, y, w * zoom * bar.health, h * zoom], [0.0, 0.0, bar.health, 1.0], alpha(bar.alpha));
        }
        p.quads
    }
}
