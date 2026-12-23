//! Lecture et enchaînement des animations, d'après Demina.AnimationPlayer.
use crate::anim::{Animation, Pose};

#[derive(Clone)]
struct Transition {
    target: usize,
    elapsed: f32,
    total: f32,
}

#[derive(Clone)]
pub struct Player<'a> {
    anims: &'a [Animation],
    current: usize,
    time: f32,
    transition: Option<Transition>,
    /// Dernière pose locale de l'animation courante : départ des transitions.
    states: Vec<Pose>,
}

fn lerp(a: Pose, b: Pose, u: f32) -> Pose {
    // Comme le jeu (MathHelper.Lerp) : les angles ne sont pas repliés.
    Pose {
        x: a.x + (b.x - a.x) * u,
        y: a.y + (b.y - a.y) * u,
        rotation: a.rotation + (b.rotation - a.rotation) * u,
    }
}

impl<'a> Player<'a> {
    pub fn new(anims: &'a [Animation], start: usize) -> Self {
        let states = anims[start].local_pose(0.0).1;
        Player { anims, current: start, time: 0.0, transition: None, states }
    }

    /// Animation demandée : la cible si une transition est en cours.
    pub fn target(&self) -> usize {
        self.transition.as_ref().map_or(self.current, |t| t.target)
    }

    /// Pose de départ de `target`, os associés par nom. Un os absent ne bouge pas.
    fn blended(&self, target: usize, u: f32) -> Vec<Pose> {
        let from = &self.anims[self.current].keyframes[0].bones;
        let to = &self.anims[target].keyframes[0].bones;
        from.iter()
            .zip(&self.states)
            .map(|(bone, &state)| match to.iter().find(|b| b.name == bone.name) {
                Some(b) => lerp(state, Pose { x: b.x, y: b.y, rotation: b.rotation }, u),
                None => state,
            })
            .collect()
    }

    /// Demande une autre animation, atteinte en `duration` secondes.
    pub fn transition_to(&mut self, target: usize, duration: f32) {
        if target == self.target() {
            return;
        }
        // Transition interrompue : repartir de la pose où elle en était.
        if let Some(t) = &self.transition {
            self.states = self.blended(t.target, t.elapsed / t.total);
        }
        self.transition = Some(Transition { target, elapsed: 0.0, total: duration.max(f32::EPSILON) });
    }

    fn wrap(&self, t: f32) -> f32 {
        let a = &self.anims[self.current];
        if a.loop_frame >= 0 && a.duration() > 0.0 {
            t % a.duration()
        } else {
            t.min(a.duration())
        }
    }

    /// Avance de dt secondes et renvoie (animation, image clé, pose locale) à dessiner.
    pub fn update(&mut self, dt: f32) -> (&'a Animation, usize, Vec<Pose>) {
        let anims = self.anims;
        match &mut self.transition {
            Some(t) => {
                t.elapsed += dt;
                let (target, over, total) = (t.target, t.elapsed - t.total, t.total);
                if over <= 0.0 {
                    // Pendant la transition, textures et hiérarchie restent celles de départ.
                    let (k, _) = anims[self.current].local_pose(self.time);
                    let pose = self.blended(target, (total + over) / total);
                    return (&anims[self.current], k, pose);
                }
                // Le temps en trop est reporté sur la nouvelle animation.
                self.current = target;
                self.time = self.wrap(over);
                self.transition = None;
            }
            None => self.time = self.wrap(self.time + dt),
        }
        let (k, local) = anims[self.current].local_pose(self.time);
        self.states.clone_from(&local);
        (&anims[self.current], k, local)
    }
}

/// Seconde animation (haut du corps) superposée à la principale.
pub struct Overlay<'a> {
    player: Player<'a>,
    /// Temps écoulé et durée du retour vers l'animation principale.
    release: Option<(f32, f32)>,
}

impl<'a> Overlay<'a> {
    /// Comme CFunc.SetBlended : part de la pose principale, puis rejoint `target`.
    pub fn new(main: &Player<'a>, target: usize, duration: f32) -> Self {
        let mut player = main.clone();
        player.transition_to(target, duration);
        Overlay { player, release: None }
    }

    pub fn request(&mut self, target: usize, duration: f32) {
        self.release = None;
        self.player.transition_to(target, duration);
    }

    pub fn release(&mut self, duration: f32) {
        self.release.get_or_insert((0.0, duration.max(f32::EPSILON)));
    }

    /// `main` est le résultat de Player::update pour l'animation principale.
    /// Renvoie None quand le retour est terminé.
    pub fn update(
        &mut self,
        dt: f32,
        main: (&'a Animation, usize, &[Pose]),
    ) -> Option<(&'a Animation, usize, Vec<Pose>)> {
        let (animation, k, mut pose) = self.player.update(dt);
        if let Some((elapsed, total)) = &mut self.release {
            *elapsed += dt;
            let u = *elapsed / *total;
            if u >= 1.0 {
                return None;
            }
            for (bone, p) in animation.keyframes[k].bones.iter().zip(&mut pose) {
                let target = main.0.keyframes[main.1].bones.iter().position(|b| b.name == bone.name);
                if let Some(i) = target {
                    *p = lerp(*p, main.2[i], u);
                }
            }
        }
        Some((animation, k, pose))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::{Bone, Keyframe};

    /// Un seul os, dont x va de `from` à `to` en une seconde.
    fn animation(from: f32, to: f32) -> Animation {
        let key = |frame, x| Keyframe {
            frame,
            trigger: String::new(),
            flip_v: false,
            flip_h: false,
            bones: vec![Bone {
                name: "os".into(),
                hidden: false,
                parent: -1,
                texture: 0,
                x,
                y: 0.0,
                rotation: 0.0,
                flip_h: false,
                flip_v: false,
            }],
        };
        Animation { frame_rate: 10, loop_frame: -1, textures: vec![], keyframes: vec![key(0, from), key(10, to)] }
    }

    fn x(p: &mut Player, dt: f32) -> f32 {
        p.update(dt).2[0].x
    }

    #[test]
    fn transition_puis_report_du_temps() {
        let anims = [animation(0.0, 0.0), animation(10.0, 20.0)];
        let mut p = Player::new(&anims, 0);
        p.transition_to(1, 0.2);
        assert!((x(&mut p, 0.1) - 5.0).abs() < 1e-4);
        // 0,1 s pour finir la transition, puis 0,5 s dans la nouvelle animation.
        assert!((x(&mut p, 0.6) - 15.0).abs() < 1e-4);
    }

    #[test]
    fn interruption_sans_saut() {
        let anims = [animation(0.0, 0.0), animation(10.0, 10.0), animation(-10.0, -10.0)];
        let mut p = Player::new(&anims, 0);
        p.transition_to(1, 0.2);
        let before = x(&mut p, 0.1);
        p.transition_to(2, 0.2);
        assert!((x(&mut p, 0.0) - before).abs() < 1e-4);
    }
}
