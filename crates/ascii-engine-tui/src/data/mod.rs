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
}
