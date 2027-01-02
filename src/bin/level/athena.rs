//! Scénario d'Athéna (Athena.cs) : la déesse enferme le joueur, les roues du labyrinthe se mettent en marche, les
//! épreuves de la ruse et de la guerre.
use super::{Keep, Scene};
use xnb2png::crowd::Crowd;
use xnb2png::game::Play;
use xnb2png::movers::Motion;

const ATHENA: &str = "athena\\athena";
/// Portes qui se referment derrière elle, dans l'ordre où elle les passe.
const GATES: [&str; 3] = ["d1", "d2", "d3"];

#[derive(Default)]
pub struct Maze {
    /// Le joueur a été prévenu qu'il lui faut des soldats.
    warned: bool,
}

impl Scene {
    pub(super) fn stage_athena(&mut self, name: &str, play: &mut Play, crowd: Option<&mut Crowd>, keep: &mut Keep) {
        let Some(crowd) = crowd else { return };
        let knows = |scene: &Scene, keep: &Keep, word: &str| scene.story.holds(&keep.saga, None, word);
        match name {
            "athena" => {
                let at = crowd.vitals(ATHENA).map(|v| v.0);
                if let Some(at) = at {
                    for gate in GATES {
                        let Some(x) = self.level.place(gate).map(|p| p.0) else { continue };
                        // AthenaDoorLogic : ouverte tant qu'elle n'est pas passée, scellée ensuite.
                        if at.0 > x {
                            self.level.throw_open(gate);
                        } else if self.level.latch(gate) && gate == GATES[0] {
                            self.level.erase("inviswall");
                        }
                    }
                    let last = self.level.place(GATES[2]).map_or(f32::MIN, |p| p.0);
                    if at.0 < last && !knows(self, keep, "obj-athena") {
                        self.story.add_world(&mut keep.saga, "obj-athena");
                    }
                }
                let turns = knows(self, keep, "obj-athena");
                self.level.rigs.iter_mut().filter(|r| r.motion == Motion::Spin && r.tag.as_deref().is_some_and(|t| t.starts_with("spin"))).for_each(|r| r.on = turns);
            }
            "athena-deception" => {
                if play.grounded() {
                    self.haven = self.level.haven(play.body.position);
                }
                let lost = play.body.position.1 > -110.0;
                if let Some(safe) = self.haven.or_else(|| self.level.haven(play.body.position)).filter(|_| lost) {
                    (play.body.position, play.body.velocity) = (safe, (0.0, 0.0));
                }
                // Une fois sa sentinelle brisée, la plateforme s'arrête et la porte cède.
                for n in 1..=3 {
                    if crowd.fell(&format!("sen{n}c")) {
                        if let Some(rig) = self.level.rig_mut(&format!("senm{n}")).filter(|r| r.on) {
                            rig.on = false;
                            self.level.unseal(&format!("sen{n}"));
                        }
                    }
                }
            }
            "athena-warfare" => {
                let soldiers = crowd.followers();
                if soldiers > 0 {
                    self.level.unbar("SpawnDoor");
                    self.maze.warned = false;
                } else if !self.maze.warned && self.since > 6.0 && knows(self, keep, "warfare-started") && !knows(self, keep, "Athena-complete") {
                    self.maze.warned = true;
                    self.announce("Use bone dust to spawn soldiers".to_string());
                }
            }
            _ => {}
        }
    }
}
