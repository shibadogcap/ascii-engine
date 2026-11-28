use std::any::Any;
use std::sync::Arc;

use crate::core::grid::Grid;
use crate::core::scene::{BallProp, Particle, SceneLighting, SceneSpace, Viewport};

#[derive(Clone, Debug)]
pub struct CastItem {
    pub species: String,
    pub variant: Option<String>,
    pub size: f64,
    pub x: f64,
    pub z: f64,
    pub heading: f64,
    pub behavior: Option<String>,
    pub collar: Option<bool>,
}

impl Default for CastItem {
    fn default() -> Self {
        CastItem {
            species: "shiba".to_string(),
            variant: None,
            size: 1.0,
            x: 0.78,
            z: 0.6,
            heading: std::f64::consts::PI - 0.22,
            behavior: None,
            collar: None,
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlayMode {
    None,
    Greet,
    Chase,
    Flee,
    Stroll,
    Orbit,
    Chill,
    Leave,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct SocialDirective {
    pub mode: PlayMode,
    pub partner_id: Option<usize>,
    pub sign: f64,
    pub anchor_x: f64,
    pub anchor_z: f64,
    pub exit_x: f64,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct PeerSnapshot {
    pub id: usize,
    pub species: String,
    pub x: f64,
    pub z: f64,
    pub heading: f64,
    pub speed: f64,
    pub scale_px: f64,
    pub center_y: f64,
    pub active_perch_id: Option<String>,
    pub ignore_overlap: bool,
    pub is_visitor: bool,
    pub play_mode: PlayMode,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ActorBounds {
    pub screen_x: f64,
    pub ground_y: f64,
    pub center_y: f64,
    pub scale_px: f64,
    pub hit_radius_px: f64,
    pub overlap_radius_px: f64,
}

#[allow(dead_code)]
pub enum WorldEvent<'a> {
    PropSpawned { day_phase: &'a str },
    Pet {
        particles: &'a mut Vec<Particle>,
        viewport: &'a Viewport,
        space: &'a dyn SceneSpace,
    },
    SetSocial(SocialDirective),
}

#[allow(dead_code)]
pub struct ActorUpdateContext<'a> {
    pub dt: f64,
    pub viewport: &'a Viewport,
    pub space: &'a dyn SceneSpace,
    pub day_phase: &'a str,
    pub pointer: Option<(f64, f64)>,
    pub peers: &'a [PeerSnapshot],
    pub ball: &'a mut BallProp,
    pub particles: &'a mut Vec<Particle>,
}

pub struct ActorRenderContext<'a> {
    pub viewport: &'a Viewport,
    pub space: &'a dyn SceneSpace,
    pub lighting: &'a SceneLighting,
    pub lane_depth_offset: f64,
}

#[allow(dead_code)]
pub trait CharacterActor {
    fn id(&self) -> usize;
    fn species(&self) -> &str;
    fn variant(&self) -> &str;
    fn set_variant(&mut self, variant: &str);
    fn x(&self) -> f64;
    fn z(&self) -> f64;
    fn heading(&self) -> f64;
    fn speed(&self) -> f64;
    fn size(&self) -> f64;
    fn is_visitor(&self) -> bool;
    fn set_visitor(&mut self, is_visitor: bool);
    fn play_mode(&self) -> PlayMode {
        PlayMode::None
    }
    fn active_perch_id(&self) -> Option<&str> {
        None
    }
    fn ignore_overlap(&self) -> bool {
        false
    }
    fn update(&mut self, ctx: &mut ActorUpdateContext<'_>);
    fn render(&self, grid: &mut Grid, ctx: &ActorRenderContext<'_>);
    fn bounds(&self, viewport: &Viewport, space: &dyn SceneSpace) -> ActorBounds;
    fn apply_overlap_nudge(
        &mut self,
        dx_norm: f64,
        dz_norm: f64,
        viewport: &Viewport,
        space: &dyn SceneSpace,
    );
    fn prop_attach(&self, _prop_kind: &str, _viewport: &Viewport, _space: &dyn SceneSpace) -> Option<(f64, f64, f64)> {
        None
    }
    fn on_event(&mut self, _event: WorldEvent<'_>) {}
    fn apply_seed(&mut self, _seed: u32) {}
    fn set_actor_time(&mut self, _t: f64) {}
    fn set_behavior_still(&mut self, _behavior: &str) {}
    fn snap_still(&mut self) {}
    fn debug_summary(&self) -> String {
        format!(
            "species={} variant={} x={:.3} z={:.3}",
            self.species(),
            self.variant(),
            self.x(),
            self.z()
        )
    }
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

pub type SpeciesFactory = Arc<dyn Fn(usize, &CastItem) -> Box<dyn CharacterActor> + Send + Sync>;

#[allow(dead_code)]
#[derive(Clone)]
pub struct SpeciesMeta {
    pub id: String,
    pub label: String,
    pub default_variant: String,
    pub variants: Vec<String>,
    pub behaviors: Vec<String>,
    pub create: SpeciesFactory,
}

pub struct CharacterRegistry {
    items: Vec<SpeciesMeta>,
}

impl Default for CharacterRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl CharacterRegistry {
    pub fn new() -> Self {
        CharacterRegistry { items: Vec::new() }
    }

    pub fn register(&mut self, meta: SpeciesMeta) {
        if let Some(pos) = self.items.iter().position(|m| m.id == meta.id) {
            self.items[pos] = meta;
        } else {
            self.items.push(meta);
        }
    }

    pub fn get(&self, id: &str) -> Option<&SpeciesMeta> {
        self.items.iter().find(|m| m.id == id)
    }

    pub fn list(&self) -> &[SpeciesMeta] {
        &self.items
    }

    pub fn create(&self, id: &str, actor_id: usize, item: &CastItem) -> Option<Box<dyn CharacterActor>> {
        self.get(id).map(|m| (m.create)(actor_id, item))
    }
}
