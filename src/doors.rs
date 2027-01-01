//! Portes : LevelDoorInteract, SameLevelDoorInteract et DoorInteract (LevelObjects.cs).
use crate::level::UNIT;

/// Serrure d'une porte ou d'un coffre : on la crochète. Un sceau, lui, demande sa clé.
#[derive(Clone, Default, Debug)]
pub struct Lock {
    pub locked: bool,
    pub sealed: bool,
    /// KeyTag de la clé qui lève le sceau ; None s'il ne tient qu'à l'histoire.
    pub key: Option<String>,
}

impl Lock {
    pub fn open(&self) -> bool {
        !self.locked && !self.sealed
    }
}

/// Porte battante : elle monte (ou glisse à droite pour SideDoor) et reste ouverte.
pub struct Door {
    /// Identifiant de l'entité, pour retrouver son image.
    pub id: i32,
    /// Indice du solide qui bloque le passage.
    pub solid: usize,
    pub side: bool,
    /// Longueur de la porte, en unités du monde.
    pub length: f32,
    pub opening: bool,
    pub risen: f32,
    pub lock: Lock,
}

/// Vitesse donnée par l'impulsion d'ouverture (masse * 2000 pendant un pas de 1/60 s).
const DOOR_SPEED: f32 = 2000.0 / 60.0;
/// Butée de la glissière : 90 % de la hauteur.
const DOOR_TRAVEL: f32 = 0.9;

impl Door {
    /// Avance l'ouverture et renvoie le déplacement de ce pas, en unités du monde.
    pub fn advance(&mut self, dt: f32) -> f32 {
        if !self.opening {
            return 0.0;
        }
        let step = (DOOR_SPEED * dt).min(self.length * DOOR_TRAVEL - self.risen).max(0.0);
        self.risen += step;
        step
    }
}

#[derive(Clone, PartialEq)]
pub enum Leads {
    /// LEVELDOOR : vers un autre niveau.
    Level(String),
    /// SAMELEVELDOOR : vers l'autre porte de même DoorID.
    Here,
}

/// Porte que l'on emprunte avec la touche d'action.
pub struct Portal {
    /// Identifiant de l'entité.
    pub id: i32,
    pub leads: Leads,
    pub door_id: String,
    /// Centre en pixels, taille en unités du monde.
    pub position: (f32, f32),
    pub size: (f32, f32),
    pub lock: Lock,
}

/// Vrai si le corps du joueur recouvre la zone (centres en pixels, tailles en unités).
pub fn overlaps(player: (f32, f32), body: (f32, f32), center: (f32, f32), size: (f32, f32)) -> bool {
    (player.0 - center.0).abs() <= (body.0 + size.0) / 2.0 * UNIT && (player.1 - center.1).abs() <= (body.1 + size.1) / 2.0 * UNIT
}

/// Position d'arrivée en venant de `from` par la porte `door_id` (ApotheonGame).
pub fn arrival(portals: &[Portal], from: &str, door_id: &str) -> Option<(f32, f32)> {
    let comes_from = |p: &&Portal| matches!(&p.leads, Leads::Level(to) if to.eq_ignore_ascii_case(from));
    let is_level = |p: &&Portal| matches!(p.leads, Leads::Level(_));
    let door = portals
        .iter()
        .find(|p| comes_from(p) && p.door_id == door_id)
        .or_else(|| portals.iter().find(comes_from))
        .or_else(|| portals.iter().find(is_level))?;
    // Les grandes entrées font apparaître 5 unités plus bas.
    let lower = if door.size.1 > 15.0 { 5.0 * UNIT } else { 0.0 };
    Some((door.position.0, door.position.1 + lower))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn portal(to: &str, door_id: &str, x: f32) -> Portal {
        Portal { id: 1, leads: Leads::Level(to.into()), door_id: door_id.into(), position: (x, 0.0), size: (5.0, 8.0), lock: Lock::default() }
    }

    #[test]
    fn arrivee_par_la_bonne_porte() {
        let portals = [portal("Ailleurs", "0", 1.0), portal("forest", "0", 2.0), portal("Forest", "1", 3.0)];
        assert_eq!(arrival(&portals, "Forest", "1"), Some((3.0, 0.0)));
        assert_eq!(arrival(&portals, "Forest", "9"), Some((2.0, 0.0)));
        assert_eq!(arrival(&portals, "Inconnu", "0"), Some((1.0, 0.0)));
    }

    #[test]
    fn la_porte_monte_jusqu_a_sa_butee() {
        let mut door = Door { id: 0, solid: 0, side: false, length: 10.0, opening: true, risen: 0.0, lock: Lock::default() };
        let total: f32 = (0..60).map(|_| door.advance(1.0 / 60.0)).sum();
        assert!((total - 9.0).abs() < 1e-4);
    }
}
