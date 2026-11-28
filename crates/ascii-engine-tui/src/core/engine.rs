use crate::core::background::SceneBackground;
use crate::core::character::{
    ActorRenderContext, ActorUpdateContext, CastItem, CharacterActor, CharacterRegistry,
    PeerSnapshot, PlayMode, SocialDirective, WorldEvent,
};
use crate::core::grid::Grid;
use crate::core::scene::{BallProp, Particle, Viewport};

pub struct SceneEngine {
    pub background: Box<dyn SceneBackground>,
    pub actors: Vec<Box<dyn CharacterActor>>,
    pub ball: BallProp,
    pub particles: Vec<Particle>,
    pub pointer: Option<(f64, f64)>,
    pub elapsed: f64,
    registry: CharacterRegistry,
    next_actor_id: usize,
    visitor_id: Option<usize>,
    visitor_cooldown: f64,
    visitor_life: f64,
    visitor_phase: u8,
    visitor_timer: f64,
    visitor_anchor_x: f64,
    visitor_anchor_z: f64,
}

impl SceneEngine {
    pub fn new(
        background: Box<dyn SceneBackground>,
        actors: Vec<Box<dyn CharacterActor>>,
        registry: CharacterRegistry,
    ) -> Self {
        let max_id = actors.iter().map(|a| a.id()).max().unwrap_or(0);
        SceneEngine {
            background,
            actors,
            ball: BallProp::new(),
            particles: Vec::new(),
            pointer: None,
            elapsed: 0.0,
            registry,
            next_actor_id: max_id + 1,
            visitor_id: None,
            visitor_cooldown: 60.0,
            visitor_life: 0.0,
            visitor_phase: 0,
            visitor_timer: 0.0,
            visitor_anchor_x: 0.5,
            visitor_anchor_z: 0.56,
        }
    }

    pub fn registry(&self) -> &CharacterRegistry {
        &self.registry
    }

    pub fn hero_species(&self) -> &str {
        self.actors.first().map(|a| a.species()).unwrap_or("shiba")
    }

    pub fn set_background(&mut self, background: Box<dyn SceneBackground>) {
        self.background = background;
    }

    pub fn switch_hero_species(&mut self, species: &str, variant: Option<&str>) -> bool {
        let Some(meta) = self.registry.get(species) else {
            return false;
        };
        let (x, z, heading, size) = self
            .actors
            .first()
            .map(|a| (a.x(), a.z(), a.heading(), a.size()))
            .unwrap_or((0.78, 0.6, std::f64::consts::PI - 0.22, 1.0));
        let chosen_variant = variant
            .filter(|v| meta.variants.iter().any(|mv| mv == v))
            .map(|v| v.to_string())
            .unwrap_or_else(|| meta.default_variant.clone());
        let item = CastItem {
            species: species.to_string(),
            variant: Some(chosen_variant),
            size,
            x,
            z,
            heading,
            behavior: if self.background.day_phase() == "night" {
                Some("nap".to_string())
            } else {
                None
            },
            collar: None,
        };
        let Some(new_hero) = self.registry.create(species, 0, &item) else {
            return false;
        };
        self.visitor_id = None;
        self.actors.clear();
        self.actors.push(new_hero);
        true
    }

    pub fn set_pointer(&mut self, ptr: Option<(f64, f64)>) {
        self.pointer = ptr;
    }

    pub fn handle_click(&mut self, col: usize, row: usize, cols: usize, rows: usize) {
        let viewport = Viewport::from_grid_and_env(cols, rows);
        let nx = col as f64 / cols.max(1) as f64;
        let ny = row as f64 / rows.max(1) as f64;
        self.pointer = Some((nx, ny));

        let mut hit_idx: Option<usize> = None;
        let mut best_z = f64::NEG_INFINITY;
        for (i, actor) in self.actors.iter().enumerate() {
            let b = actor.bounds(&viewport, self.background.space());
            let scale_rows = b.scale_px / viewport.cell_h;
            let gx = actor.x() * cols as f64;
            let gy = b.center_y / viewport.cell_h;
            let dx = col as f64 - gx;
            let dy = row as f64 - gy;
            if dx * dx + dy * dy < (scale_rows * 0.9) * (scale_rows * 0.9) && actor.z() >= best_z {
                best_z = actor.z();
                hit_idx = Some(i);
            }
        }

        if let Some(i) = hit_idx {
            let space = self.background.space();
            self.actors[i].on_event(WorldEvent::Pet {
                particles: &mut self.particles,
                viewport: &viewport,
                space,
            });
        } else {
            let z = self
                .background
                .space()
                .screen_y_to_z(row as f64 * viewport.cell_h, rows as f64 * viewport.cell_h);
            self.toss_ball(nx, z);
        }
    }

    pub fn toss_ball(&mut self, x: f64, z: f64) {
        self.ball.toss(x, z);
        let phase = self.background.day_phase().to_string();
        for actor in &mut self.actors {
            if !actor.is_visitor() {
                actor.on_event(WorldEvent::PropSpawned { day_phase: &phase });
            }
        }
    }

    pub fn trigger_visitor(&mut self, species: Option<&str>) {
        if self.visitor_id.is_some() || self.actors.is_empty() {
            return;
        }
        let target_species = species.unwrap_or_else(|| self.hero_species()).to_string();
        let Some(meta) = self.registry.get(&target_species) else {
            return;
        };
        let hero_variant = self.actors[0].variant().to_string();
        let guest_variant = meta
            .variants
            .iter()
            .find(|v| *v != &hero_variant)
            .cloned()
            .unwrap_or_else(|| meta.default_variant.clone());
        let vid = self.next_actor_id;
        self.next_actor_id += 1;
        let item = CastItem {
            species: target_species.clone(),
            variant: Some(guest_variant),
            size: 0.96,
            x: 0.12,
            z: 0.5,
            heading: 0.0,
            behavior: Some("trot".to_string()),
            collar: None,
        };
        let Some(mut guest) = self.registry.create(&target_species, vid, &item) else {
            return;
        };
        guest.set_visitor(true);
        guest.on_event(WorldEvent::SetSocial(SocialDirective {
            mode: PlayMode::Greet,
            partner_id: Some(self.actors[0].id()),
            sign: 1.0,
            anchor_x: 0.5,
            anchor_z: 0.62,
            exit_x: 0.98,
        }));
        self.actors.push(guest);
        self.visitor_id = Some(vid);
        self.visitor_life = 25.0;
        self.visitor_phase = 0;
        self.visitor_timer = 4.0;
        self.visitor_cooldown = 300.0;
    }

    pub fn step_actors_only(&mut self, dt: f64, cols: usize, rows: usize) {
        self.step_world(dt, cols, rows, false);
    }

    pub fn step(&mut self, dt: f64, cols: usize, rows: usize) {
        self.elapsed += dt;
        self.background.tick(dt);
        self.step_world(dt, cols, rows, true);
    }

    fn step_world(&mut self, dt: f64, cols: usize, rows: usize, run_visitor_logic: bool) {
        let viewport = Viewport::from_grid_and_env(cols, rows);
        let space = self.background.space();

        if let Some(holder_id) = self.ball.caught_by {
            if let Some(holder) = self.actors.iter().find(|a| a.id() == holder_id) {
                if let Some((bx, bz, bh)) = holder.prop_attach("ball", &viewport, space) {
                    self.ball.x = bx;
                    self.ball.z = bz;
                    self.ball.h = bh;
                }
            }
        }
        self.ball.update(dt);

        if run_visitor_logic {
            self.update_visitor(dt);
        }

        let day_phase = self.background.day_phase().to_string();
        let space = self.background.space();
        let snapshots: Vec<PeerSnapshot> = self
            .actors
            .iter()
            .map(|a| {
                let b = a.bounds(&viewport, space);
                PeerSnapshot {
                    id: a.id(),
                    species: a.species().to_string(),
                    x: a.x(),
                    z: a.z(),
                    heading: a.heading(),
                    speed: a.speed(),
                    scale_px: b.scale_px,
                    center_y: b.center_y,
                    active_perch_id: a.active_perch_id().map(|s| s.to_string()),
                    ignore_overlap: a.ignore_overlap(),
                    is_visitor: a.is_visitor(),
                    play_mode: a.play_mode(),
                }
            })
            .collect();

        for actor in &mut self.actors {
            let mut ctx = ActorUpdateContext {
                dt,
                viewport: &viewport,
                space,
                day_phase: &day_phase,
                pointer: self.pointer,
                peers: &snapshots,
                ball: &mut self.ball,
                particles: &mut self.particles,
            };
            actor.update(&mut ctx);
        }

        self.resolve_overlap(&viewport);

        for p in &mut self.particles {
            p.age += dt;
            p.row_y -= dt * 10.0;
        }
        self.particles.retain(|p| p.age < p.max_age);
    }

    fn update_visitor(&mut self, dt: f64) {
        let Some(vid) = self.visitor_id else {
            self.visitor_cooldown -= dt;
            if self.visitor_cooldown <= 0.0 {
                self.trigger_visitor(None);
            }
            return;
        };

        let Some(hero) = self.actors.first() else {
            self.visitor_id = None;
            return;
        };
        let hero_id = hero.id();
        let hero_x = hero.x();
        let hero_z = hero.z();

        let Some(v_idx) = self.actors.iter().position(|a| a.id() == vid) else {
            self.visitor_id = None;
            return;
        };

        self.visitor_life -= dt;
        self.visitor_timer -= dt;

        if self.visitor_phase == 1 {
            self.visitor_anchor_x = (hero_x + 0.12).clamp(0.15, 0.85);
            self.visitor_anchor_z = (hero_z + 0.05).clamp(0.3, 0.85);
            self.actors[v_idx].on_event(WorldEvent::SetSocial(SocialDirective {
                mode: PlayMode::Stroll,
                partner_id: Some(hero_id),
                sign: 1.0,
                anchor_x: self.visitor_anchor_x,
                anchor_z: self.visitor_anchor_z,
                exit_x: 0.98,
            }));
        }

        if self.visitor_timer <= 0.0 {
            match self.visitor_phase {
                0 => {
                    self.visitor_phase = 1;
                    self.visitor_timer = 12.0;
                    let vx = self.actors[v_idx].x();
                    let vz = self.actors[v_idx].z();
                    self.visitor_anchor_x = 0.35 + (vz * 37.0).fract() * 0.3;
                    self.visitor_anchor_z = 0.45 + (vx * 53.0).fract() * 0.25;
                    self.actors[v_idx].on_event(WorldEvent::SetSocial(SocialDirective {
                        mode: PlayMode::Stroll,
                        partner_id: Some(hero_id),
                        sign: 1.0,
                        anchor_x: self.visitor_anchor_x,
                        anchor_z: self.visitor_anchor_z,
                        exit_x: 0.98,
                    }));
                }
                1 => {
                    self.visitor_phase = 2;
                    self.visitor_timer = 5.0;
                    self.actors[v_idx].on_event(WorldEvent::SetSocial(SocialDirective {
                        mode: PlayMode::Leave,
                        partner_id: None,
                        sign: 1.0,
                        anchor_x: 0.98,
                        anchor_z: 0.55,
                        exit_x: 0.98,
                    }));
                }
                _ => {
                    self.actors.remove(v_idx);
                    self.visitor_id = None;
                    return;
                }
            }
        }

        if self.visitor_life <= 0.0 {
            self.actors.remove(v_idx);
            self.visitor_id = None;
        }
    }

    fn resolve_overlap(&mut self, viewport: &Viewport) {
        if self.actors.len() < 2 {
            return;
        }
        let space = self.background.space();
        let yard_w = viewport.cols.max(1) as f64;
        let yard_h = (viewport.rows as f64 * (space.floor_bottom_y() - space.horizon_y())).max(1.0);

        for i in 0..self.actors.len() {
            for j in (i + 1)..self.actors.len() {
                if self.actors[i].ignore_overlap() || self.actors[j].ignore_overlap() {
                    continue;
                }
                let ba = self.actors[i].bounds(viewport, space);
                let bb = self.actors[j].bounds(viewport, space);
                if (ba.center_y - bb.center_y).abs() > (ba.scale_px + bb.scale_px) * 0.56 {
                    continue;
                }
                let za = space.z_slope(self.actors[i].z());
                let zb = space.z_slope(self.actors[j].z());
                let dx = (self.actors[j].x() - self.actors[i].x()) * yard_w;
                let dz = ((self.actors[j].z() - self.actors[i].z()) * yard_h * (za + zb) * 0.5) / 0.8;
                let dist = (dx * dx + dz * dz).sqrt();
                let min_dist = (ba.overlap_radius_px + bb.overlap_radius_px) * 0.68;
                if dist < min_dist && dist > 1e-3 {
                    let nx = dx / dist;
                    let nz = dz / dist;
                    let depth = (min_dist - dist) * 0.18;
                    let sa = self.actors[i].speed();
                    let sb = self.actors[j].speed();
                    let (wa, wb) = if sa < 0.04 && sb >= 0.04 {
                        (0.08, 0.92)
                    } else if sb < 0.04 && sa >= 0.04 {
                        (0.92, 0.08)
                    } else {
                        let sum = sa + sb;
                        if sum > 0.08 {
                            let r = (sa / sum).clamp(0.2, 0.8);
                            (r, 1.0 - r)
                        } else {
                            (0.5, 0.5)
                        }
                    };
                    let shift_x = (nx * depth) / yard_w;
                    let shift_za = (nz * depth * 0.8) / (yard_h * za);
                    let shift_zb = (nz * depth * 0.8) / (yard_h * zb);
                    self.actors[i].apply_overlap_nudge(-shift_x * wa, -shift_za * wa, viewport, space);
                    self.actors[j].apply_overlap_nudge(shift_x * wb, shift_zb * wb, viewport, space);
                }
            }
        }
    }

    pub fn render_to_grid(&mut self, grid: &mut Grid) {
        let viewport = Viewport::from_grid_and_env(grid.cols, grid.rows);
        grid.clear();

        self.background.render(grid, self.elapsed);

        let lighting = self.background.lighting();
        let space = self.background.space();

        let mut order: Vec<usize> = (0..self.actors.len()).collect();
        order.sort_by(|&a, &b| {
            self.actors[a]
                .z()
                .partial_cmp(&self.actors[b].z())
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let total = order.len();
        for (rank, &idx) in order.iter().enumerate() {
            let lane_depth_offset = crate::core::scene::depth_for_z(self.actors[idx].z())
                + (total - rank) as f64 * 0.02;
            let ctx = ActorRenderContext {
                viewport: &viewport,
                space,
                lighting: &lighting,
                lane_depth_offset,
            };
            self.actors[idx].render(grid, &ctx);
        }

        for p in &self.particles {
            let t = p.age / p.max_age.max(0.01);
            if !(0.05..=0.95).contains(&t) {
                continue;
            }
            let c = if p.is_accent {
                lighting.mono_ink
            } else {
                lighting.mono_muted
            };
            grid.write(p.col_x as i64, p.row_y as i64, p.ch, c, 4.0);
        }

        self.ball.render(grid, &viewport, space, &lighting);
    }
}
