pub mod background_runtime;
pub mod rig_runtime;
pub mod sdf_runtime;
pub mod spec;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::core::background::{BackgroundConfig, BackgroundMeta, BackgroundRegistry};
use crate::core::character::{CastItem, CharacterActor, CharacterRegistry, SpeciesMeta};
use crate::core::json::parse_json;
use crate::data::background_runtime::DataSceneBackground;
use crate::data::rig_runtime::DataCharacterActor;
use crate::data::spec::{
    parse_animal_spec, parse_background_spec, parse_zoo_pack, AnimalSpecV1, BackgroundSpecV1,
};

const MAX_SPEC_FILE_BYTES: u64 = 2 * 1024 * 1024;

pub fn read_limited_json_file(path: &Path) -> Result<String, String> {
    let meta = fs::metadata(path)
        .map_err(|e| format!("failed to inspect {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("not a regular file: {}", path.display()));
    }
    if meta.len() > MAX_SPEC_FILE_BYTES {
        return Err(format!(
            "file {} exceeds {} byte limit",
            path.display(),
            MAX_SPEC_FILE_BYTES
        ));
    }
    fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))
}

pub fn load_animal_file(path: &Path) -> Result<Arc<AnimalSpecV1>, String> {
    let raw = read_limited_json_file(path)?;
    let val = parse_json(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_animal_spec(&val).map(Arc::new)
}

pub fn load_background_file(path: &Path) -> Result<Arc<BackgroundSpecV1>, String> {
    let raw = read_limited_json_file(path)?;
    let val = parse_json(&raw).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_background_spec(&val).map(Arc::new)
}

pub fn register_animal_spec(reg: &mut CharacterRegistry, spec: Arc<AnimalSpecV1>) {
    let id = spec.id.clone();
    let label = spec.display_label();
    let default_variant = spec.default_variant.clone();
    let variants = spec.variant_order.clone();
    let behaviors = spec.behavior.supported.clone();
    reg.register(SpeciesMeta {
        id,
        label,
        default_variant,
        variants,
        behaviors,
        create: Arc::new(move |actor_id: usize, item: &CastItem| {
            Box::new(DataCharacterActor::new(Arc::clone(&spec), actor_id, item))
                as Box<dyn CharacterActor>
        }),
    });
}

pub fn register_background_spec(reg: &mut BackgroundRegistry, spec: Arc<BackgroundSpecV1>) {
    let id = spec.id.clone();
    let label = spec.display_label();
    reg.register(BackgroundMeta {
        id,
        label,
        create: Arc::new(move |cfg: &BackgroundConfig| {
            Box::new(DataSceneBackground::new(Arc::clone(&spec), cfg))
        }),
    });
}

pub fn register_zoo_pack(
    bg_reg: &mut BackgroundRegistry,
    char_reg: &mut CharacterRegistry,
    json_str: &str,
) -> Result<(Vec<String>, Vec<String>), String> {
    let val = parse_json(json_str).map_err(|e| e.to_string())?;
    let pack = parse_zoo_pack(&val)?;
    let mut bg_ids = Vec::with_capacity(pack.backgrounds.len());
    let mut anim_ids = Vec::with_capacity(pack.animals.len());
    for bg in pack.backgrounds {
        bg_ids.push(bg.id.clone());
        register_background_spec(bg_reg, Arc::new(bg));
    }
    for anim in pack.animals {
        anim_ids.push(anim.id.clone());
        register_animal_spec(char_reg, Arc::new(anim));
    }
    Ok((anim_ids, bg_ids))
}

fn sorted_subdirs(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("failed to read directory {}: {e}", dir.display()))?;
    for entry in entries {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        if path.is_dir() {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

pub fn load_zoo_directory(
    dir: &Path,
    bg_reg: &mut BackgroundRegistry,
    char_reg: &mut CharacterRegistry,
) -> Result<(Vec<String>, Vec<String>), String> {
    if !dir.is_dir() {
        return Err(format!("zoo path is not a directory: {}", dir.display()));
    }

    let mut anim_ids = Vec::new();
    let mut bg_ids = Vec::new();

    let bg_root = dir.join("backgrounds");
    if bg_root.is_dir() {
        for sub in sorted_subdirs(&bg_root)? {
            let file = sub.join("background.json");
            if file.is_file() {
                let spec = load_background_file(&file)?;
                bg_ids.push(spec.id.clone());
                register_background_spec(bg_reg, spec);
            }
        }
    }

    let anim_root = dir.join("animals");
    if anim_root.is_dir() {
        for sub in sorted_subdirs(&anim_root)? {
            let file = sub.join("animal.json");
            if file.is_file() {
                let spec = load_animal_file(&file)?;
                anim_ids.push(spec.id.clone());
                register_animal_spec(char_reg, spec);
            }
        }
    }

    // Prefer live source directories so animal/background edits reflect immediately without rebuilding dist/.
    if !anim_ids.is_empty() || !bg_ids.is_empty() {
        return Ok((anim_ids, bg_ids));
    }

    let pack_path = dir.join("dist").join("zoo-pack.json");
    if pack_path.is_file() {
        let raw = read_limited_json_file(&pack_path)?;
        return register_zoo_pack(bg_reg, char_reg, &raw);
    }

    Err(format!(
        "no animal.json, background.json, or dist/zoo-pack.json found in {}",
        dir.display()
    ))
}

pub fn find_default_zoo_dir() -> Option<PathBuf> {
    if let Ok(env_dir) = std::env::var("ASCII_ZOO_DIR") {
        let p = PathBuf::from(env_dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    for candidate in ["./ascii-zoo", "../ascii-zoo", "../../ascii-zoo", "/data/ascii-zoo"] {
        let p = PathBuf::from(candidate);
        if p.join("animals").is_dir() || p.join("dist").join("zoo-pack.json").is_file() {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::engine::SceneEngine;
    use crate::core::grid::Grid;

    fn sample_animal_json(id: &str, locomotion: &str) -> String {
        let rig_extra = match locomotion {
            "quadruped" => r#", "quadruped": { "sockets": [[0.25, 0.08], [0.25, -0.08], [-0.25, 0.08], [-0.25, -0.08]], "frontRootOffset": [0.06, -0.03, 0.08], "hindRootOffset": [-0.01, -0.02, 0.08], "frontLengths": [0.2, 0.2], "hindLengths": { "femurStand": 0.18, "femurFold": 0.15, "tibia": 0.17, "metatarsal": 0.17 }, "legRadii": { "frontUpper": [0.05, 0.04], "frontLower": [0.04, 0.03], "hindUpper": [0.07, 0.05], "hindMid": [0.05, 0.03], "hindLower": [0.03, 0.025], "paw": [0.04, 0.025, 0.03], "pawForwardOffset": 0.02, "blendK": 0.04 } }"#,
            "biped" => r#", "biped": { "stanceZ": 0.09, "hipOffset": [0.0, -0.04], "stepStride": 0.22, "stepLift": 0.05, "legRadii": [0.04, 0.028], "foot": [0.07, 0.022, 0.05], "wing": { "rootOffset": [0.0, 0.04, 0.14], "tipOffset": [-0.04, -0.18, 0.22], "ra": 0.04, "rb": 0.02 } }"#,
            "swim" => r#", "swim": { "baseAltitude": 0.42, "bobAmp": 0.06, "bobFreq": 1.6, "undulateFreq": 4.2, "undulateAmp": 0.08, "fins": [{ "attach": "chest", "a": [0.0, -0.04, 0.08], "b": [-0.1, -0.1, 0.16], "ra": 0.03, "rb": 0.015, "mirrorZ": true, "waveAmp": 0.04 }] }"#,
            _ => r#", "hover": { "baseAltitude": 0.44, "bobAmp": 0.06, "bobFreq": 2.4, "wingFlapFreq": 10.0, "wingFlapAmp": 0.18, "wing": { "rootOffset": [0.0, 0.04, 0.08], "tipOffset": [-0.1, 0.14, 0.24], "ra": 0.04, "rb": 0.018 } }"#,
        };
        let tail_kind = if locomotion == "swim" { "fan_fin" } else { "curled" };
        format!(
            r#"{{
  "schemaVersion": 1,
  "id": "{id}",
  "label": {{ "en": "{id}" }},
  "locomotion": "{locomotion}",
  "defaultVariant": "def",
  "rig": {{
    "spine": {{ "hip": [-0.22, 0.42], "chest": [0.18, 0.46], "head": [0.32, 0.68] }}
    {rig_extra}
  }},
  "geometry": {{
    "parts": [
      {{ "id": "torso", "space": "body", "shape": "round_cone", "op": "smin", "k": 0.08, "a": {{ "joint": "hip" }}, "b": {{ "joint": "chest" }}, "ra": 0.14, "rb": 0.16 }},
      {{ "id": "skull", "space": "head", "shape": "sphere", "op": "union", "center": [0.0, 0.0, 0.0], "radius": 0.14 }}
    ],
    "tail": {{ "kind": "{tail_kind}" }}
  }},
  "materials": {{
    "slots": [
      {{ "name": "primary", "isPrimary": true }},
      {{ "name": "accent" }},
      {{ "name": "ink", "isInk": true }}
    ],
    "face": {{
      "eyes": {{ "material": "ink", "center": [0.09, 0.02, 0.08], "radii": [0.03, 0.03, 0.03] }}
    }}
  }},
  "variants": {{
    "def": {{
      "label": {{ "en": "Default" }},
      "palettes": {{ "day": {{ "primary": [200, 120, 60], "accent": [240, 220, 200], "ink": [20, 20, 24] }} }}
    }}
  }}
}}"#
        )
    }

    fn sample_bg_json(id: &str, layers_json: &str) -> String {
        format!(
            r##"{{
  "schemaVersion": 1,
  "id": "{id}",
  "label": {{ "en": "{id}" }},
  "space": {{ "kind": "perspective_ground", "horizonY": 0.45, "floorBottomY": 0.89, "perspPow": 1.38 }},
  "themes": {{
    "day": {{ "isDark": false, "background": "#f4f6f3", "monoInk": [28, 36, 46] }}
  }},
  "layers": {layers_json}
}}"##
        )
    }

    #[test]
    fn inline_locomotions_and_backgrounds_render_non_empty() {
        let hill_layers = r#"[
          { "type": "sky_gradient" },
          { "type": "hills", "far": { "base": 0.07, "amp1": 0.03, "freq1": 5.0, "phase1": 0.5, "amp2": 0.01, "freq2": 10.0, "phase2": 1.5 } },
          { "type": "horizon_line" }
        ]"#;
        let room_layers = r#"[
          { "type": "room_frame", "floorPattern": "tatami", "window": { "x0": 0.25, "x1": 0.75, "y0": 0.08, "y1": 0.34 } },
          { "type": "ascii_props", "items": [{ "x": 0.3, "y": 0.7, "lines": ["(___)"] }] }
        ]"#;
        let water_layers = r#"[
          { "type": "water_surface", "surfaceY": 0.14 },
          { "type": "seaweed", "strands": [{ "x": 0.2, "height": 0.25 }] },
          { "type": "motes", "drift": "bubble", "glyphs": ["o", "."], "count": 6 }
        ]"#;

        for (loco, bg_layers) in [
            ("quadruped", hill_layers),
            ("biped", room_layers),
            ("swim", water_layers),
            ("hover", hill_layers),
        ] {
            let mut bg_reg = BackgroundRegistry::new();
            let mut char_reg = CharacterRegistry::new();
            let a_json = parse_json(&sample_animal_json("critter", loco)).expect("json animal");
            let b_json = parse_json(&sample_bg_json("stage", bg_layers)).expect("json bg");
            let a_spec = Arc::new(parse_animal_spec(&a_json).expect("valid animal"));
            let b_spec = Arc::new(parse_background_spec(&b_json).expect("valid bg"));
            register_animal_spec(&mut char_reg, a_spec);
            register_background_spec(&mut bg_reg, b_spec);

            let bg = bg_reg
                .create("stage", &BackgroundConfig::default())
                .expect("bg created");
            let actor = char_reg
                .create("critter", 0, &CastItem { species: "critter".into(), ..Default::default() })
                .expect("actor created");
            let mut engine = SceneEngine::new(bg, vec![actor], char_reg);
            engine.step(0.05, 80, 24);
            let mut grid = Grid::new(80, 24);
            engine.render_to_grid(&mut grid);
            let non_space = grid.cells.iter().filter(|c| c.ch != ' ').count();
            assert!(non_space > 20, "expected rendered cells for {loco}, got {non_space}");
        }
    }

    #[test]
    fn validation_rejects_bad_id_forbidden_keys_and_out_of_range() {
        let bad_id = parse_json(&sample_animal_json("BAD ID!", "quadruped")).unwrap();
        assert!(parse_animal_spec(&bad_id).is_err());

        let proto = r#"{"schemaVersion":1,"__proto__":1,"id":"ok","label":{"en":"Ok"}}"#;
        assert!(parse_json(proto).is_err());

        let bad_bg = parse_json(
            r##"{"schemaVersion":1,"id":"badbg","label":{"en":"Bad"},"space":{"kind":"perspective_ground","horizonY":0.95,"floorBottomY":0.5,"perspPow":1.0},"themes":{"day":{"isDark":false,"background":"#ffffff","monoInk":[0,0,0]}},"layers":[]}"##,
        )
        .unwrap();
        assert!(parse_background_spec(&bad_bg).is_err());
    }

    struct TempDirGuard(PathBuf);

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn unique_test_dir(tag: &str) -> TempDirGuard {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "ascii_engine_test_{tag}_{}_{}",
            std::process::id(),
            nanos
        ));
        fs::create_dir_all(&path).expect("create temp test root");
        TempDirGuard(path)
    }

    #[test]
    fn load_zoo_directory_prefers_source_files_over_dist_pack() {
        let simple_layers = r#"[
          { "type": "sky_gradient" },
          { "type": "horizon_line" }
        ]"#;
        let stale_pack = format!(
            r#"{{ "schemaVersion": 1, "animals": [{}], "backgrounds": [{}] }}"#,
            sample_animal_json("stale", "quadruped"),
            sample_bg_json("oldbg", simple_layers),
        );

        let both_dir = unique_test_dir("both");
        let dist_dir = both_dir.0.join("dist");
        let anim_dir = both_dir.0.join("animals").join("fresh");
        let bg_dir = both_dir.0.join("backgrounds").join("newbg");
        fs::create_dir_all(&dist_dir).unwrap();
        fs::create_dir_all(&anim_dir).unwrap();
        fs::create_dir_all(&bg_dir).unwrap();
        fs::write(dist_dir.join("zoo-pack.json"), &stale_pack).unwrap();
        fs::write(anim_dir.join("animal.json"), sample_animal_json("fresh", "quadruped")).unwrap();
        fs::write(bg_dir.join("background.json"), sample_bg_json("newbg", simple_layers)).unwrap();

        let mut bg_reg = BackgroundRegistry::new();
        let mut char_reg = CharacterRegistry::new();
        let (anim_ids, bg_ids) = load_zoo_directory(&both_dir.0, &mut bg_reg, &mut char_reg)
            .expect("load source-over-dist");
        assert_eq!(anim_ids, vec!["fresh".to_string()]);
        assert_eq!(bg_ids, vec!["newbg".to_string()]);
        assert!(bg_reg.create("newbg", &BackgroundConfig::default()).is_some());
        assert!(bg_reg.create("oldbg", &BackgroundConfig::default()).is_none());
        assert!(char_reg
            .create("fresh", 0, &CastItem { species: "fresh".into(), ..Default::default() })
            .is_some());
        assert!(char_reg
            .create("stale", 0, &CastItem { species: "stale".into(), ..Default::default() })
            .is_none());

        let pack_only_dir = unique_test_dir("pack_only");
        let pack_dist = pack_only_dir.0.join("dist");
        fs::create_dir_all(&pack_dist).unwrap();
        fs::write(pack_dist.join("zoo-pack.json"), &stale_pack).unwrap();

        let mut pack_bg_reg = BackgroundRegistry::new();
        let mut pack_char_reg = CharacterRegistry::new();
        let (pack_anims, pack_bgs) =
            load_zoo_directory(&pack_only_dir.0, &mut pack_bg_reg, &mut pack_char_reg)
                .expect("load fallback dist pack");
        assert_eq!(pack_anims, vec!["stale".to_string()]);
        assert_eq!(pack_bgs, vec!["oldbg".to_string()]);
        assert!(pack_bg_reg.create("oldbg", &BackgroundConfig::default()).is_some());
        assert!(pack_char_reg
            .create("stale", 0, &CastItem { species: "stale".into(), ..Default::default() })
            .is_some());
    }

    fn custom_animal_json(id: &str, locomotion: &str, rig_extra: &str, behavior_extra: &str) -> String {
        let tail_kind = if locomotion == "swim" { "fan_fin" } else { "curled" };
        let bh = if behavior_extra.is_empty() {
            String::new()
        } else {
            format!(", \"behavior\": {behavior_extra}")
        };
        format!(
            r#"{{
  "schemaVersion": 1,
  "id": "{id}",
  "label": {{ "en": "{id}" }},
  "locomotion": "{locomotion}",
  "defaultVariant": "def",
  "rig": {{
    "spine": {{ "hip": [-0.22, 0.42], "chest": [0.18, 0.46], "head": [0.32, 0.68] }}
    {rig_extra}
  }},
  "geometry": {{
    "parts": [
      {{ "id": "torso", "space": "body", "shape": "round_cone", "op": "smin", "k": 0.08, "a": {{ "joint": "hip" }}, "b": {{ "joint": "chest" }}, "ra": 0.14, "rb": 0.16 }},
      {{ "id": "skull", "space": "head", "shape": "sphere", "op": "union", "center": [0.0, 0.0, 0.0], "radius": 0.14 }}
    ],
    "tail": {{ "kind": "{tail_kind}" }}
  }},
  "materials": {{
    "slots": [
      {{ "name": "primary", "isPrimary": true }},
      {{ "name": "accent" }},
      {{ "name": "ink", "isInk": true }}
    ],
    "face": {{
      "eyes": {{ "material": "ink", "center": [0.09, 0.02, 0.08], "radii": [0.03, 0.03, 0.03] }}
    }}
  }},
  "variants": {{
    "def": {{
      "label": {{ "en": "Default" }},
      "palettes": {{ "day": {{ "primary": [200, 120, 60], "accent": [240, 220, 200], "ink": [20, 20, 24] }} }}
    }}
  }}
  {bh}
}}"#
        )
    }

    #[test]
    fn data_driven_bound_and_gallop_gait() {
        let simple_bg = sample_bg_json("stage", r#"[{"type":"horizon_line"}]"#);
        let bg_spec = Arc::new(parse_background_spec(&parse_json(&simple_bg).unwrap()).unwrap());

        let bound_rig = r#", "quadruped": { "sockets": [[0.24, 0.08], [0.24, -0.08], [-0.24, 0.08], [-0.24, -0.08]], "frontRootOffset": [0.06, -0.03, 0.08], "hindRootOffset": [-0.01, -0.02, 0.08], "frontLengths": [0.2, 0.2], "hindLengths": { "femurStand": 0.18, "femurFold": 0.15, "tibia": 0.17, "metatarsal": 0.17 }, "gait": { "mode": "bound", "boundCycleSec": 0.64, "boundHeight": 0.64, "boundPitchAmp": 0.34, "boundLeadLag": 0.0 }, "legRadii": { "frontUpper": [0.05, 0.04], "frontLower": [0.04, 0.03], "hindUpper": [0.07, 0.05], "hindMid": [0.05, 0.03], "hindLower": [0.03, 0.025], "paw": [0.04, 0.025, 0.03], "pawForwardOffset": 0.02, "blendK": 0.04 } }"#;
        let bound_spec = Arc::new(parse_animal_spec(&parse_json(&custom_animal_json("hopper", "quadruped", bound_rig, "")).unwrap()).unwrap());

        let gallop_rig = r#", "quadruped": { "sockets": [[0.24, 0.08], [0.24, -0.08], [-0.24, 0.08], [-0.24, -0.08]], "frontRootOffset": [0.06, -0.03, 0.08], "hindRootOffset": [-0.01, -0.02, 0.08], "frontLengths": [0.2, 0.2], "hindLengths": { "femurStand": 0.18, "femurFold": 0.15, "tibia": 0.17, "metatarsal": 0.17 }, "gait": { "mode": "walk", "gallopThreshold": 1.38, "boundCycleSec": 0.44, "boundHeight": 0.24, "boundPitchAmp": 0.2, "boundLeadLag": 0.14 }, "legRadii": { "frontUpper": [0.05, 0.04], "frontLower": [0.04, 0.03], "hindUpper": [0.07, 0.05], "hindMid": [0.05, 0.03], "hindLower": [0.03, 0.025], "paw": [0.04, 0.025, 0.03], "pawForwardOffset": 0.02, "blendK": 0.04 } }"#;
        let gallop_spec = Arc::new(parse_animal_spec(&parse_json(&custom_animal_json("runner", "quadruped", gallop_rig, r#"{"default":"trot","cruiseSpeed":[0.55,0.8],"zoomiesSpeed":1.85}"#)).unwrap()).unwrap());

        let mut bg_reg = BackgroundRegistry::new();
        register_background_spec(&mut bg_reg, bg_spec);
        let mut char_reg = CharacterRegistry::new();
        register_animal_spec(&mut char_reg, bound_spec);
        register_animal_spec(&mut char_reg, gallop_spec);

        // 1. Bound gait jumps & pitches synchronously
        let bg = bg_reg.create("stage", &BackgroundConfig::default()).unwrap();
        let h_actor = char_reg.create("hopper", 0, &CastItem { species: "hopper".into(), behavior: Some("trot".into()), ..Default::default() }).unwrap();
        let mut engine = SceneEngine::new(bg, vec![h_actor], char_reg);
        let mut max_jump = 0.0_f64;
        let mut max_pitch = -10.0_f64;
        let mut min_pitch = 10.0_f64;
        let mut max_paw_asym = 0.0_f64;
        for _ in 0..60 {
            engine.step(0.05, 100, 32);
            let da = engine.actors[0].as_any_mut().downcast_ref::<DataCharacterActor>().unwrap();
            let (_hop, jump, _, _, _) = da.debug_motion_state();
            let pose = da.compute_pose();
            max_jump = max_jump.max(jump);
            max_pitch = max_pitch.max(pose.body_pitch);
            min_pitch = min_pitch.min(pose.body_pitch);
            if let (Some(fr), Some(fl)) = (pose.front_right, pose.front_left) {
                max_paw_asym = max_paw_asym.max((fr.paw.x - fl.paw.x).abs());
            }
        }
        assert!(max_jump > 0.35, "expected bound jump > 0.35, got {max_jump}");
        assert!(max_pitch > 0.05 && min_pitch < -0.02, "expected pitch oscillation, got {min_pitch}..{max_pitch}");
        assert!(max_paw_asym < 0.03, "expected symmetric paws for leadLag=0, got {max_paw_asym}");

        // 2. Walk stays walk on trot, transitions to asymmetric gallop on zoomies
        assert!(engine.switch_hero_species("runner", None));
        {
            let da = engine.actors[0].as_any_mut().downcast_mut::<DataCharacterActor>().unwrap();
            da.set_behavior_still("trot");
        }
        for _ in 0..20 {
            engine.step(0.05, 100, 32);
            let da = engine.actors[0].as_any_mut().downcast_ref::<DataCharacterActor>().unwrap();
            let (hop, jump, _, _, _) = da.debug_motion_state();
            assert!(!hop && jump == 0.0, "expected standard walk/trot below threshold");
        }
        {
            let da = engine.actors[0].as_any_mut().downcast_mut::<DataCharacterActor>().unwrap();
            da.set_behavior_timed("zoomies", 5.0);
        }
        let mut gallop_seen = false;
        let mut gallop_max_jump = 0.0_f64;
        let mut gallop_max_asym = 0.0_f64;
        let mut gallop_max_span = 0.0_f64;
        let mut gallop_min_span = 9.0_f64;
        for _ in 0..45 {
            engine.step(0.05, 100, 32);
            let da = engine.actors[0].as_any_mut().downcast_ref::<DataCharacterActor>().unwrap();
            let (hop, jump, _, _, _) = da.debug_motion_state();
            let pose = da.compute_pose();
            if hop {
                gallop_seen = true;
            }
            gallop_max_jump = gallop_max_jump.max(jump);
            if let (Some(fr), Some(fl)) = (pose.front_right, pose.front_left) {
                gallop_max_asym = gallop_max_asym.max((fr.paw.x - fl.paw.x).abs());
            }
            if let (Some(fr), Some(hr)) = (pose.front_right, pose.hind_right) {
                let span = fr.paw.x - hr.paw.x;
                gallop_max_span = gallop_max_span.max(span);
                gallop_min_span = gallop_min_span.min(span);
            }
        }
        assert!(gallop_seen && gallop_max_jump > 0.12, "expected gallop transition in zoomies (jump={gallop_max_jump})");
        assert!(gallop_max_asym > 0.025, "expected asymmetric leading/trailing paws in gallop, got {gallop_max_asym}");
        assert!(gallop_max_span > 0.75 && gallop_min_span < 0.38, "expected rotary gallop extension ({gallop_max_span}) and collection ({gallop_min_span})");
    }

    #[test]
    fn swim_and_hover_3d_vertical_and_perch() {
        let simple_bg = sample_bg_json("stage", r#"[{"type":"horizon_line"}]"#);
        let bg_spec = Arc::new(parse_background_spec(&parse_json(&simple_bg).unwrap()).unwrap());

        let swim_rig = r#", "swim": { "baseAltitude": 0.42, "bobAmp": 0.06, "bobFreq": 1.6, "undulateFreq": 4.2, "undulateAmp": 0.08, "depthRange": [0.22, 0.82], "verticalSpeed": 0.3, "pitchGain": 2.2, "bankGain": 0.2, "fins": [{ "attach": "chest", "a": [0.0, -0.04, 0.08], "b": [-0.1, -0.1, 0.16], "ra": 0.03, "rb": 0.015, "mirrorZ": true, "waveAmp": 0.04 }] }"#;
        let fish_spec = Arc::new(parse_animal_spec(&parse_json(&custom_animal_json("fishy", "swim", swim_rig, "")).unwrap()).unwrap());

        let hover_perch_rig = r#", "hover": { "baseAltitude": 0.2, "bobAmp": 0.04, "bobFreq": 1.7, "wingFlapFreq": 8.5, "wingFlapAmp": 0.24, "flightAltitudeRange": [0.18, 0.46], "verticalSpeed": 0.28, "canPerch": true, "foldedWingTip": [-0.11, -0.15, 0.145], "wing": { "rootOffset": [0.0, 0.04, 0.1], "tipOffset": [-0.14, 0.16, 0.3], "ra": 0.05, "rb": 0.018 } }"#;
        let perch_spec = Arc::new(parse_animal_spec(&parse_json(&custom_animal_json("owly", "hover", hover_perch_rig, "")).unwrap()).unwrap());

        let hover_air_rig = r#", "hover": { "baseAltitude": 0.2, "bobAmp": 0.04, "bobFreq": 2.0, "wingFlapFreq": 14.0, "wingFlapAmp": 0.22, "flightAltitudeRange": [0.2, 0.44], "verticalSpeed": 0.24, "canPerch": false, "wing": { "rootOffset": [0.0, 0.04, 0.08], "tipOffset": [-0.1, 0.14, 0.24], "ra": 0.04, "rb": 0.018 } }"#;
        let hummer_spec = Arc::new(parse_animal_spec(&parse_json(&custom_animal_json("hummer", "hover", hover_air_rig, "")).unwrap()).unwrap());

        let mut bg_reg = BackgroundRegistry::new();
        register_background_spec(&mut bg_reg, bg_spec);
        let mut char_reg = CharacterRegistry::new();
        register_animal_spec(&mut char_reg, fish_spec);
        register_animal_spec(&mut char_reg, perch_spec);
        register_animal_spec(&mut char_reg, hummer_spec);

        let bg = bg_reg.create("stage", &BackgroundConfig::default()).unwrap();
        let fish = char_reg.create("fishy", 0, &CastItem { species: "fishy".into(), behavior: Some("trot".into()), ..Default::default() }).unwrap();
        let mut engine = SceneEngine::new(bg, vec![fish], char_reg);

        let mut min_sy = 1.0_f64;
        let mut max_sy = 0.0_f64;
        let mut max_pitch = 0.0_f64;
        for _ in 0..45 {
            engine.step(0.1, 100, 32);
            let da = engine.actors[0].as_any_mut().downcast_ref::<DataCharacterActor>().unwrap();
            let (_, _, sy, _, _) = da.debug_motion_state();
            let pose = da.compute_pose();
            assert!((0.22..=0.82).contains(&sy), "swim depth out of range: {sy}");
            min_sy = min_sy.min(sy);
            max_sy = max_sy.max(sy);
            max_pitch = max_pitch.max(pose.body_pitch.abs());
        }
        assert!(max_sy - min_sy > 0.05 || max_pitch > 0.02, "expected 3D vertical swim movement");

        assert!(engine.switch_hero_species("owly", None));
        {
            let da = engine.actors[0].as_any_mut().downcast_mut::<DataCharacterActor>().unwrap();
            da.set_behavior_still("trot");
        }
        engine.step(0.1, 100, 32);
        {
            let da = engine.actors[0].as_any_mut().downcast_ref::<DataCharacterActor>().unwrap();
            let (_, _, _, lift, fold) = da.debug_motion_state();
            assert!(lift > 0.14 && fold < 0.2, "expected owl airborne in trot (lift={lift}, fold={fold})");
        }
        {
            let da = engine.actors[0].as_any_mut().downcast_mut::<DataCharacterActor>().unwrap();
            da.set_behavior_timed("sit", 6.0);
        }
        for _ in 0..40 {
            engine.step(0.1, 100, 32);
        }
        {
            let da = engine.actors[0].as_any_mut().downcast_ref::<DataCharacterActor>().unwrap();
            let (_, _, _, lift, fold) = da.debug_motion_state();
            let pose = da.compute_pose();
            assert!(lift < 0.04 && fold > 0.85, "expected owl landed and folded wings (lift={lift}, fold={fold})");
            let wr = pose.wing_right.expect("wing_right");
            assert!(wr.tip.y < pose.chest.y, "expected folded wing tip below chest");
        }

        assert!(engine.switch_hero_species("hummer", None));
        {
            let da = engine.actors[0].as_any_mut().downcast_mut::<DataCharacterActor>().unwrap();
            da.set_behavior_still("sit");
        }
        for _ in 0..10 {
            engine.step(0.1, 100, 32);
        }
        {
            let da = engine.actors[0].as_any_mut().downcast_ref::<DataCharacterActor>().unwrap();
            let (_, _, _, lift, fold) = da.debug_motion_state();
            assert!(lift > 0.16 && fold < 0.1, "expected canPerch=false bird to stay airborne");
        }
    }

    #[test]
    fn tatami_room_perspective_renders_cleanly() {
        let room_json = r##"{
  "schemaVersion": 1,
  "id": "washitsu",
  "label": { "en": "Washitsu" },
  "space": { "kind": "perspective_ground", "horizonY": 0.42, "floorBottomY": 0.9, "perspPow": 1.35 },
  "themes": {
    "day": { "isDark": false, "background": "#f4efe4", "monoInk": [44, 38, 32], "monoMid": [108, 94, 78], "monoMuted": [164, 148, 126], "monoAccent": [186, 98, 46] },
    "night": { "isDark": true, "background": "#12151e", "monoInk": [232, 226, 214], "monoMid": [162, 152, 142], "monoMuted": [96, 94, 104], "monoAccent": [234, 166, 94] }
  },
  "layers": [
    { "type": "room_frame", "wallBottomY": 0.42, "floorPattern": "tatami", "window": { "x0": 0.34, "x1": 0.86, "y0": 0.12, "y1": 0.4, "mullions": true, "showSky": true } }
  ]
}"##;
        let bg_spec = Arc::new(parse_background_spec(&parse_json(room_json).unwrap()).unwrap());
        let mut bg_reg = BackgroundRegistry::new();
        register_background_spec(&mut bg_reg, bg_spec);

        for th in ["day", "night"] {
            let cfg = BackgroundConfig {
                theme: Some(th.to_string()),
                ..Default::default()
            };
            let mut bg = bg_reg.create("washitsu", &cfg).unwrap();
            let mut grid = Grid::new(100, 32);
            bg.render(&mut grid, 0.5);
            let non_space = grid.cells.iter().filter(|c| c.ch != ' ').count();
            let has_persp = grid.cells.iter().any(|c| c.ch == '/' || c.ch == '\\');
            let has_beam = grid.cells.iter().any(|c| c.ch == '=');
            assert!(non_space > 120, "expected rich washitsu cells for {th}, got {non_space}");
            assert!(has_persp && has_beam, "expected perspective diagonals and beams for {th}");
        }
    }

    #[test]
    fn variant_geometry_overrides_and_size_scale_do_not_mutate_base() {
        let owl_json = r##"{
  "schemaVersion": 1,
  "id": "testowl",
  "label": { "en": "Test Owl" },
  "locomotion": "hover",
  "defaultVariant": "mimizuku",
  "rig": {
    "spine": { "hip": [-0.08, 0.25], "chest": [0.02, 0.45], "head": [0.06, 0.68] },
    "hover": { "baseAltitude": 0.36, "bobAmp": 0.05, "bobFreq": 2.4, "wingFlapFreq": 9.0, "wingFlapAmp": 0.2, "canPerch": true }
  },
  "geometry": {
    "parts": [
      { "space": "body", "shape": "ellipsoid", "op": "union", "center": { "joint": "chest" }, "radii": [0.22, 0.25, 0.21] },
      { "id": "ear_tuft", "space": "head", "shape": "round_cone", "op": "union", "mirrorZ": true, "a": [-0.02, 0.14, 0.11], "b": [-0.06, 0.30, 0.19], "ra": 0.036, "rb": 0.012 }
    ]
  },
  "materials": {
    "slots": [ { "name": "primary", "isPrimary": true }, { "name": "ink", "isInk": true } ],
    "face": { "eyes": { "material": "ink", "center": [0.14, 0.03, 0.1], "radii": [0.05, 0.05, 0.05] } }
  },
  "variants": {
    "mimizuku": { "label": { "en": "Horned" }, "palettes": { "day": { "primary": [130, 95, 65], "ink": [20, 16, 12] } }, "sizeScale": 1.0 },
    "shiro": {
      "label": { "en": "Snowy" },
      "sizeScale": 0.75,
      "palettes": { "day": { "primary": [240, 240, 245], "ink": [20, 18, 22] } },
      "partOverrides": { "ear_tuft": { "hidden": true } },
      "extraParts": [
        { "id": "crown_puff", "space": "head", "shape": "sphere", "op": "union", "center": [0.02, 0.19, 0.0], "radius": 0.12 }
      ],
      "faceOverrides": {
        "eyes": { "material": "ink", "center": [0.16, 0.04, 0.14], "radii": [0.08, 0.08, 0.08] }
      }
    }
  }
}"##;
        let spec = Arc::new(parse_animal_spec(&parse_json(owl_json).unwrap()).unwrap());
        assert_eq!(spec.parts.len(), 2);
        let (m_parts, _, m_face) = crate::data::sdf_runtime::resolve_variant_geometry(&spec, "mimizuku");
        let (s_parts, _, s_face) = crate::data::sdf_runtime::resolve_variant_geometry(&spec, "shiro");
        assert_eq!(m_parts.len(), 2);
        assert!(m_parts.iter().any(|p| p.id == "ear_tuft"));
        assert!(!s_parts.iter().any(|p| p.id == "ear_tuft"));
        assert!(s_parts.iter().any(|p| p.id == "crown_puff"));
        assert!(s_face.eyes.unwrap().radii[0] > m_face.eyes.unwrap().radii[0]);
        assert_eq!(spec.variants["shiro"].size_scale, 0.75);
    }

    #[test]
    fn tank_frame_shoreline_amphibious_and_perch_depth_render_cleanly() {
        let stage_json = r##"{
  "schemaVersion": 1,
  "id": "shoretest",
  "label": { "en": "Shore Test" },
  "space": {
    "kind": "perspective_ground",
    "horizonY": 0.34,
    "floorBottomY": 0.92,
    "perspPow": 1.08,
    "water": { "mode": "front", "surfaceY": 0.57, "shoreZ": 0.44, "shoreWaveAmp": 0.04, "depthRange": [0.6, 0.9] },
    "perches": [
      { "id": "bollard", "x": 0.84, "z": 0.28, "y": 0.43, "width": 0.08, "kinds": ["bird", "jump"] }
    ]
  },
  "themes": {
    "day": {
      "isDark": false, "background": "#e8eef2",
      "skyTop": [126, 178, 224], "skyMid": [174, 210, 236], "skyHorizon": [224, 236, 240],
      "monoInk": [30, 34, 42], "monoMid": [96, 108, 120], "monoMuted": [152, 162, 172], "monoAccent": [196, 118, 54],
      "celestial": [250, 214, 116], "celestialGlow": [232, 244, 250],
      "accentFar": [110, 146, 152], "accentNear": [68, 122, 134], "ground": [198, 184, 152]
    }
  },
  "layers": [
    { "type": "shoreline", "foamGlyphs": ["~", "-"], "causticBed": true, "bankSlopeRows": 2, "ripples": true },
    { "type": "tank_frame", "hoodHeightY": 0.14, "wallBottomY": 0.78 },
    { "type": "ascii_props", "items": [
      { "x": 0.1, "y": 0.96, "anchor": "bottom", "foreground": true, "lines": ["\\|/"] }
    ] }
  ]
}"##;
        let bg_spec = Arc::new(parse_background_spec(&parse_json(stage_json).unwrap()).unwrap());
        let mut bg_reg = BackgroundRegistry::new();
        register_background_spec(&mut bg_reg, bg_spec);
        let cfg = BackgroundConfig { theme: Some("day".to_string()), ..Default::default() };
        let mut bg = bg_reg.create("shoretest", &cfg).unwrap();
        let mut grid = Grid::new(100, 32);
        bg.render(&mut grid, 0.5);
        assert_eq!(bg.space().perches().len(), 1);
        assert!(bg.space().shore_z_at(0.5, 0.0) < 0.6);
        assert!(bg.space().is_point_in_water(0.5, 0.75, 0.0));
        assert!(!bg.space().is_point_in_water(0.5, 0.22, 0.0));
        let fg_cell = grid.cells[(grid.rows - 2) * grid.cols + 10];
        assert!(fg_cell.depth < 5.0 || grid.cells.iter().any(|c| c.depth < 5.0 && c.ch != ' '));
    }

    #[test]
    fn aquatic_amphibious_dive_gallop_stride_and_jump_perch_behave_cleanly() {
        let peng_json = r##"{
  "schemaVersion": 1,
  "id": "peng",
  "label": { "en": "Peng" },
  "locomotion": "biped",
  "defaultVariant": "emperor",
  "rig": {
    "pawY": 0.03,
    "spine": { "hip": [-0.04, 0.2], "chest": [0.02, 0.5], "head": [0.04, 0.78] },
    "biped": {
      "stanceZ": 0.08, "hipOffset": [0.0, -0.04], "stepStride": 0.24, "stepLift": 0.05, "legRadii": [0.04, 0.03], "foot": [0.08, 0.025, 0.055],
      "wing": { "rootOffset": [0.02, -0.02, 0.14], "tipOffset": [-0.02, -0.22, 0.2], "ra": 0.04, "rb": 0.02 }
    },
    "aquatic": {
      "swimSpeed": [1.25, 1.85], "swimZoomiesSpeed": 2.4, "verticalSpeed": 0.28, "pitchGain": 1.6, "bankGain": 0.24,
      "swimPose": { "hip": [-0.3, 0.42], "chest": [0.08, 0.45], "head": [0.32, 0.47], "headPitch": 0.04 },
      "wingStrokeFreq": 6.4, "wingStrokeAmp": 0.3, "undulateFreq": 4.5, "undulateAmp": 0.04, "trailLegs": true, "preferWater": 0.5
    }
  },
  "geometry": { "parts": [ { "space": "body", "shape": "capsule", "op": "union", "a": { "joint": "hip" }, "b": { "joint": "chest" }, "r": 0.16 } ] },
  "materials": { "slots": [ { "name": "primary", "isPrimary": true }, { "name": "ink", "isInk": true } ] },
  "variants": { "emperor": { "label": { "en": "Emperor" }, "palettes": { "day": { "primary": [40, 48, 60] } } } }
}"##;
        let rabbit_json = r##"{
  "schemaVersion": 1,
  "id": "bun",
  "label": { "en": "Bun" },
  "locomotion": "quadruped",
  "defaultVariant": "white",
  "rig": {
    "pawY": 0.035,
    "spine": { "hip": [-0.22, 0.44], "chest": [0.16, 0.46], "head": [0.32, 0.66] },
    "quadruped": {
      "sockets": [[0.2, 0.11], [0.2, -0.11], [-0.22, 0.11], [-0.22, -0.11]],
      "frontRootOffset": [0.02, -0.02, 0.09],
      "hindRootOffset": [0.0, 0.0, 0.1],
      "frontLengths": [0.22, 0.22],
      "hindLengths": { "femurStand": 0.2, "femurFold": 0.18, "tibia": 0.22, "metatarsal": 0.14 },
      "gait": { "mode": "bound", "boundCycleSec": 0.44, "boundHeight": 0.56, "boundPitchAmp": 0.36, "boundStride": 1.28, "boundSpineFlex": 0.16 },
      "legRadii": { "frontUpper": [0.05, 0.04], "frontLower": [0.04, 0.03], "hindUpper": [0.08, 0.05], "hindMid": [0.05, 0.04], "hindLower": [0.04, 0.03], "paw": [0.05, 0.03, 0.04], "pawForwardOffset": 0.02, "blendK": 0.05 }
    }
  },
  "geometry": { "parts": [ { "space": "body", "shape": "capsule", "op": "union", "a": { "joint": "hip" }, "b": { "joint": "chest" }, "r": 0.16 } ] },
  "materials": { "slots": [ { "name": "primary", "isPrimary": true }, { "name": "ink", "isInk": true } ] },
  "behavior": { "cruiseSpeed": [1.15, 1.55], "paceVariation": 0.25, "canPerch": true, "perchChance": 1.0, "maxPerchLift": 0.2 },
  "variants": { "white": { "label": { "en": "White" }, "palettes": { "day": { "primary": [240, 238, 234] } } } }
}"##;
        let shore_json = r##"{
  "schemaVersion": 1,
  "id": "shore_smoke",
  "label": { "en": "Shore Smoke" },
  "space": {
    "kind": "perspective_ground",
    "horizonY": 0.34,
    "floorBottomY": 0.92,
    "perspPow": 1.08,
    "water": { "mode": "front", "surfaceY": 0.57, "shoreZ": 0.44, "shoreWaveAmp": 0.02, "depthRange": [0.6, 0.9] },
    "perches": [ { "id": "stump", "x": 0.4, "z": 0.32, "y": 0.46, "width": 0.08, "kinds": ["bird", "jump"] } ]
  },
  "themes": { "day": { "isDark": false, "background": "#e8eef2", "monoInk": [30, 34, 42] } },
  "layers": [ { "type": "shoreline" } ]
}"##;
        let mut reg = CharacterRegistry::new();
        register_animal_spec(&mut reg, Arc::new(parse_animal_spec(&parse_json(peng_json).unwrap()).unwrap()));
        register_animal_spec(&mut reg, Arc::new(parse_animal_spec(&parse_json(rabbit_json).unwrap()).unwrap()));
        let mut bg_reg = BackgroundRegistry::new();
        register_background_spec(&mut bg_reg, Arc::new(parse_background_spec(&parse_json(shore_json).unwrap()).unwrap()));
        let bg = bg_reg.create("shore_smoke", &BackgroundConfig::default()).unwrap();
        let a0 = reg.create("peng", 0, &CastItem { species: "peng".into(), x: 0.5, z: 0.22, behavior: Some("sit".into()), ..Default::default() }).unwrap();
        let a1 = reg.create("peng", 1, &CastItem { species: "peng".into(), x: 0.5, z: 0.78, behavior: Some("trot".into()), ..Default::default() }).unwrap();
        let a2 = reg.create("bun", 2, &CastItem { species: "bun".into(), x: 0.38, z: 0.32, behavior: Some("trot".into()), ..Default::default() }).unwrap();
        let mut engine = SceneEngine::new(bg, vec![a0, a1, a2], reg);
        engine.step(0.05, 100, 32);
        let p_land = engine.actors[0].as_any_mut().downcast_mut::<DataCharacterActor>().unwrap().compute_pose();
        let p_water = engine.actors[1].as_any_mut().downcast_mut::<DataCharacterActor>().unwrap().compute_pose();
        assert!(p_land.head.y > 0.65 && p_water.head.x > 0.25 && p_water.head.y < 0.55,
            "expected upright peng on land (hy={}) and horizontal swim in water (hx={}, hy={})",
            p_land.head.y, p_water.head.x, p_water.head.y);

        // Bunny settles cleanly & shows spine flex across bound cycle
        for _ in 0..10 {
            engine.step(0.05, 100, 32);
        }
        let mut min_chest_x = 1e6_f64;
        let mut max_chest_x = -1e6_f64;
        for _ in 0..14 {
            engine.step(0.05, 100, 32);
            let b_pose = engine.actors[2].as_any_mut().downcast_mut::<DataCharacterActor>().unwrap().compute_pose();
            min_chest_x = min_chest_x.min(b_pose.chest.x);
            max_chest_x = max_chest_x.max(b_pose.chest.x);
        }
        assert!(max_chest_x - min_chest_x > 0.04, "expected spine flex during bound ({min_chest_x}..{max_chest_x})");

        {
            let bun = engine.actors[2].as_any_mut().downcast_mut::<DataCharacterActor>().unwrap();
            bun.set_behavior_timed("sit", 5.0);
        }
        for _ in 0..25 {
            engine.step(0.05, 100, 32);
        }
        let vp = crate::core::scene::Viewport::from_grid_and_env(100, 32);
        let bounds = engine.actors[2].bounds(&vp, engine.background.space());
        assert!(bounds.ground_y / vp.css_h < 0.50, "expected rabbit perched on stump (normY={})", bounds.ground_y / vp.css_h);

        // Swim actor on a front-water shore stage stays vertically inside waterZone.depthRange ([0.60, 0.90])
        let fish_json = r##"{
  "schemaVersion": 1,
  "id": "koi_smoke",
  "label": { "en": "Koi" },
  "locomotion": "swim",
  "defaultVariant": "aka",
  "rig": {
    "pawY": 0.04,
    "spine": { "hip": [-0.24, 0.42], "chest": [0.14, 0.44], "head": [0.3, 0.45] },
    "swim": { "depthRange": [0.22, 0.82], "verticalSpeed": 0.22, "pitchGain": 1.8 }
  },
  "geometry": { "parts": [ { "space": "body", "shape": "capsule", "op": "union", "a": { "joint": "hip" }, "b": { "joint": "chest" }, "r": 0.14 } ] },
  "materials": { "slots": [ { "name": "primary", "isPrimary": true }, { "name": "ink", "isInk": true } ] },
  "variants": { "aka": { "label": { "en": "Aka" }, "palettes": { "day": { "primary": [230, 80, 40] } } } }
}"##;
        let mut reg_fish = CharacterRegistry::new();
        register_animal_spec(&mut reg_fish, Arc::new(parse_animal_spec(&parse_json(fish_json).unwrap()).unwrap()));
        let bg2 = bg_reg.create("shore_smoke", &BackgroundConfig::default()).unwrap();
        let f0 = reg_fish.create("koi_smoke", 9, &CastItem { species: "koi_smoke".into(), x: 0.4, z: 0.72, behavior: Some("trot".into()), ..Default::default() }).unwrap();
        let mut eng2 = SceneEngine::new(bg2, vec![f0], reg_fish);
        let fb0 = eng2.actors[0].bounds(&vp, eng2.background.space());
        let fy0 = fb0.ground_y / vp.css_h;
        assert!(fy0 >= 0.58 && fy0 <= 0.92, "expected frame-0 fish clamped to shore water (normY={fy0})");
        for _ in 0..20 {
            eng2.step(0.05, 100, 32);
        }
        let fb1 = eng2.actors[0].bounds(&vp, eng2.background.space());
        let fy1 = fb1.ground_y / vp.css_h;
        assert!(fy1 >= 0.58 && fy1 <= 0.92, "expected stepped fish to stay in shore water (normY={fy1})");

        // Regression test 1: bound bunny advances >= 1.0 BL over 1.0s (no stationary scurrying)
        let lawn_json = r##"{
  "schemaVersion": 1,
  "id": "lawn_smoke",
  "label": { "en": "Lawn Smoke" },
  "space": { "kind": "perspective_ground", "horizonY": 0.45, "floorBottomY": 0.89, "perspPow": 1.38 },
  "themes": { "day": { "isDark": false, "background": "#e8eef2", "monoInk": [30, 34, 42] } },
  "layers": [ { "type": "horizon_line" } ]
}"##;
        register_background_spec(&mut bg_reg, Arc::new(parse_background_spec(&parse_json(lawn_json).unwrap()).unwrap()));
        let hop_bun_json = r##"{
  "schemaVersion": 1,
  "id": "hop_bun",
  "label": { "en": "Hop Bun" },
  "locomotion": "quadruped",
  "defaultVariant": "white",
  "rig": {
    "pawY": 0.035,
    "spine": { "hip": [-0.22, 0.44], "chest": [0.16, 0.46], "head": [0.32, 0.66] },
    "quadruped": {
      "sockets": [[0.2, 0.11], [0.2, -0.11], [-0.22, 0.11], [-0.22, -0.11]],
      "frontRootOffset": [0.02, -0.02, 0.09],
      "hindRootOffset": [0.0, 0.0, 0.1],
      "frontLengths": [0.22, 0.22],
      "hindLengths": { "femurStand": 0.2, "femurFold": 0.18, "tibia": 0.22, "metatarsal": 0.14 },
      "gait": { "mode": "bound", "boundCycleSec": 0.44, "boundHeight": 0.56, "boundPitchAmp": 0.36, "boundStride": 1.28, "boundSpineFlex": 0.16 },
      "legRadii": { "frontUpper": [0.05, 0.04], "frontLower": [0.04, 0.03], "hindUpper": [0.08, 0.05], "hindMid": [0.05, 0.04], "hindLower": [0.04, 0.03], "paw": [0.05, 0.03, 0.04], "pawForwardOffset": 0.02, "blendK": 0.05 }
    }
  },
  "geometry": { "parts": [ { "space": "body", "shape": "capsule", "op": "union", "a": { "joint": "hip" }, "b": { "joint": "chest" }, "r": 0.16 } ] },
  "materials": { "slots": [ { "name": "primary", "isPrimary": true }, { "name": "ink", "isInk": true } ] },
  "behavior": { "cruiseSpeed": [1.35, 1.65], "paceVariation": 0.15, "dayWeights": { "day": { "hop": 1.0 } } },
  "variants": { "white": { "label": { "en": "White" }, "palettes": { "day": { "primary": [240, 238, 234] } } } }
}"##;
        let mut reg_bun = CharacterRegistry::new();
        register_animal_spec(&mut reg_bun, Arc::new(parse_animal_spec(&parse_json(hop_bun_json).unwrap()).unwrap()));
        let mut eng_bun = SceneEngine::new(
            bg_reg.create("lawn_smoke", &BackgroundConfig::default()).unwrap(),
            vec![reg_bun.create("hop_bun", 20, &CastItem { species: "hop_bun".into(), x: 0.16, z: 0.52, behavior: Some("hop".into()), ..Default::default() }).unwrap()],
            reg_bun,
        );
        for _ in 0..6 {
            eng_bun.step(0.05, 100, 32);
        }
        let mut prev_b = eng_bun.actors[0].bounds(&vp, eng_bun.background.space());
        let mut moved_bl = 0.0_f64;
        for _ in 0..40 {
            eng_bun.step(0.05, 100, 32);
            let cur_b = eng_bun.actors[0].bounds(&vp, eng_bun.background.space());
            moved_bl += (cur_b.screen_x - prev_b.screen_x).hypot(cur_b.ground_y - prev_b.ground_y) / prev_b.scale_px.max(1.0);
            prev_b = cur_b;
        }
        assert!(moved_bl >= 2.2, "expected bound travel >= 2.2 BL over 2s, got {moved_bl}");

        // Regression test 2: owl perching never warps across frames from far approach through touchdown
        let owl_json = r##"{
  "schemaVersion": 1,
  "id": "owl_smoke",
  "label": { "en": "Owl" },
  "locomotion": "hover",
  "defaultVariant": "mori",
  "rig": {
    "pawY": 0.03,
    "spine": { "hip": [-0.08, 0.24], "chest": [0.04, 0.5], "head": [0.1, 0.72] },
    "hover": { "flightAltitudeRange": [0.18, 0.42], "verticalSpeed": 0.26, "canPerch": true }
  },
  "geometry": { "parts": [ { "space": "body", "shape": "capsule", "op": "union", "a": { "joint": "hip" }, "b": { "joint": "chest" }, "r": 0.14 } ] },
  "materials": { "slots": [ { "name": "primary", "isPrimary": true }, { "name": "ink", "isInk": true } ] },
  "behavior": { "cruiseSpeed": [1.2, 1.6], "perchChance": 1.0 },
  "variants": { "mori": { "label": { "en": "Mori" }, "palettes": { "day": { "primary": [120, 90, 60] } } } }
}"##;
        let mut reg_owl = CharacterRegistry::new();
        register_animal_spec(&mut reg_owl, Arc::new(parse_animal_spec(&parse_json(owl_json).unwrap()).unwrap()));
        let bg_owl = bg_reg.create("shore_smoke", &BackgroundConfig::default()).unwrap();
        let o0 = reg_owl.create("owl_smoke", 11, &CastItem { species: "owl_smoke".into(), x: 0.82, z: 0.22, behavior: Some("trot".into()), ..Default::default() }).unwrap();
        let mut eng_owl = SceneEngine::new(bg_owl, vec![o0], reg_owl);
        eng_owl.step(0.05, 100, 32);
        {
            let owl = eng_owl.actors[0].as_any_mut().downcast_mut::<DataCharacterActor>().unwrap();
            owl.set_behavior_timed("sit", 8.0);
        }
        let mut prev_pos = {
            let b = eng_owl.actors[0].bounds(&vp, eng_owl.background.space());
            (b.screen_x / vp.css_w, b.center_y / vp.css_h)
        };
        let mut max_jump = 0.0_f64;
        for _ in 0..80 {
            eng_owl.step(0.05, 100, 32);
            let b = eng_owl.actors[0].bounds(&vp, eng_owl.background.space());
            let cur = (b.screen_x / vp.css_w, b.center_y / vp.css_h);
            max_jump = max_jump.max((cur.0 - prev_pos.0).hypot(cur.1 - prev_pos.1));
            prev_pos = cur;
        }
        assert!(max_jump < 0.045, "owl perching should glide smoothly without warping (max_jump={max_jump})");

        // Regression test 3: koi pixels on shore stay strictly below the shoreline wave row even at size=1.3
        let mut reg_fish2 = CharacterRegistry::new();
        register_animal_spec(&mut reg_fish2, Arc::new(parse_animal_spec(&parse_json(fish_json).unwrap()).unwrap()));
        let mut eng_fish = SceneEngine::new(
            bg_reg.create("shore_smoke", &BackgroundConfig::default()).unwrap(),
            vec![reg_fish2.create("koi_smoke", 12, &CastItem { species: "koi_smoke".into(), size: 1.3, x: 0.5, z: 0.72, behavior: Some("trot".into()), ..Default::default() }).unwrap()],
            reg_fish2,
        );
        eng_fish.step(0.05, 96, 30);
        let mut grid = Grid::new(96, 30);
        eng_fish.render_to_grid(&mut grid);
        for row in 0..30 {
            for col in 0..96 {
                let cell = &grid.cells[row * 96 + col];
                if cell.ch != ' ' && cell.depth >= 8.0 && cell.depth < 80.0 {
                    let nx = col as f64 / 95.0;
                    let shore_z = eng_fish.background.space().shore_z_at(nx, eng_fish.elapsed);
                    let shore_row = (eng_fish.background.space().z_to_screen_y(shore_z, 30.0).round() as usize).clamp(5, 25);
                    assert!(row > shore_row, "fish pixel '{}' at (col={col}, row={row}) climbed above shore_row={shore_row}", cell.ch);
                }
            }
        }
    }
}
