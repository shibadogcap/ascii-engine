use std::any::Any;
use std::sync::Arc;

use crate::core::grid::Grid;
use crate::core::math::Rgb;
use crate::core::scene::{SceneLighting, SceneSpace};

#[derive(Clone, Debug)]
pub struct BackgroundConfig {
    pub theme: Option<String>,
    pub time: Option<String>,
    pub lat: f64,
    pub lon: f64,
    pub tz: f64,
    pub weather: Option<String>,
    pub bg_style: String,
    pub skip_live_weather: bool,
    pub still: bool,
}

impl Default for BackgroundConfig {
    fn default() -> Self {
        BackgroundConfig {
            theme: None,
            time: None,
            lat: 35.6762,
            lon: 139.6503,
            tz: 540.0,
            weather: None,
            bg_style: "scenic".to_string(),
            skip_live_weather: false,
            still: false,
        }
    }
}

#[allow(dead_code)]
pub trait SceneBackground {
    fn id(&self) -> &str;
    fn tick(&mut self, dt: f64);
    fn render(&mut self, grid: &mut Grid, t: f64);
    fn lighting(&self) -> SceneLighting;
    fn space(&self) -> &dyn SceneSpace;
    fn day_phase(&self) -> &str;
    fn clear_color(&self) -> Rgb;
    fn on_cycle_theme(&mut self) -> bool {
        false
    }
    fn on_cycle_weather(&mut self) -> bool {
        false
    }
    fn on_refresh_weather(&mut self) {}
    fn debug_info(&self) -> Option<String> {
        None
    }
    fn as_any_mut(&mut self) -> &mut dyn Any;
}

pub type BackgroundFactory = Arc<dyn Fn(&BackgroundConfig) -> Box<dyn SceneBackground> + Send + Sync>;

#[allow(dead_code)]
#[derive(Clone)]
pub struct BackgroundMeta {
    pub id: String,
    pub label: String,
    pub create: BackgroundFactory,
}

pub struct BackgroundRegistry {
    items: Vec<BackgroundMeta>,
}

impl Default for BackgroundRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl BackgroundRegistry {
    pub fn new() -> Self {
        BackgroundRegistry { items: Vec::new() }
    }

    pub fn register(&mut self, meta: BackgroundMeta) {
        if let Some(pos) = self.items.iter().position(|m| m.id == meta.id) {
            self.items[pos] = meta;
        } else {
            self.items.push(meta);
        }
    }

    pub fn get(&self, id: &str) -> Option<&BackgroundMeta> {
        self.items.iter().find(|m| m.id == id)
    }

    pub fn list(&self) -> &[BackgroundMeta] {
        &self.items
    }

    pub fn create(&self, id: &str, cfg: &BackgroundConfig) -> Option<Box<dyn SceneBackground>> {
        self.get(id).map(|m| (m.create)(cfg))
    }
}
