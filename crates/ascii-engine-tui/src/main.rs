//! ascii-engine — data-driven 3D SDF ASCII scene engine and terminal CLI.

use crossterm::event::{self, Event, KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use crossterm::{cursor, execute, terminal};
use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ascii_engine::backgrounds::weather;
use ascii_engine::core::background::{BackgroundConfig, BackgroundRegistry};
use ascii_engine::core::character::{CastItem, CharacterRegistry};
use ascii_engine::core::engine::SceneEngine;
use ascii_engine::core::grid::{diff_frame, full_frame, plain_frame, Grid};
use ascii_engine::data::{
    find_default_zoo_dir, load_animal_file, load_background_file, load_zoo_directory,
    register_animal_spec, register_background_spec,
};

struct Config {
    still: bool,
    plain: bool,
    list: bool,
    zoo_dir: Option<PathBuf>,
    animal_files: Vec<PathBuf>,
    background_files: Vec<PathBuf>,
    validate_animal: Option<PathBuf>,
    validate_background: Option<PathBuf>,
    theme: Option<String>,
    time: Option<String>,
    lat: f64,
    lon: f64,
    tz: f64,
    size: Option<(usize, usize)>,
    dog_only: bool,
    background: Option<String>,
    species: Option<String>,
    variant: Option<String>,
    cast_spec: Option<String>,
    behavior: Option<String>,
    toss: Option<(f64, f64)>,
    sim: f64,
    weather: Option<String>,
    weather_report: bool,
    seed: u32,
}

fn parse_args() -> Config {
    let mut cfg = Config {
        still: false,
        plain: false,
        list: false,
        zoo_dir: None,
        animal_files: Vec::new(),
        background_files: Vec::new(),
        validate_animal: None,
        validate_background: None,
        theme: None,
        time: None,
        lat: 35.6762,
        lon: 139.6503,
        tz: 540.0,
        size: None,
        dog_only: false,
        background: None,
        species: None,
        variant: None,
        cast_spec: None,
        behavior: None,
        toss: None,
        sim: 0.0,
        weather: None,
        weather_report: false,
        seed: 1,
    };
    for arg in std::env::args().skip(1) {
        if arg == "--still" {
            cfg.still = true;
        } else if arg == "--weather-report" {
            cfg.weather_report = true;
        } else if arg == "--plain" {
            cfg.plain = true;
        } else if arg == "--list" {
            cfg.list = true;
        } else if arg == "--dog" {
            cfg.dog_only = true;
        } else if let Some(v) = arg.strip_prefix("--zoo=") {
            cfg.zoo_dir = Some(PathBuf::from(v));
        } else if let Some(v) = arg.strip_prefix("--animal-file=") {
            cfg.animal_files.push(PathBuf::from(v));
        } else if let Some(v) = arg.strip_prefix("--background-file=") {
            cfg.background_files.push(PathBuf::from(v));
        } else if let Some(v) = arg.strip_prefix("--validate-animal=") {
            cfg.validate_animal = Some(PathBuf::from(v));
        } else if let Some(v) = arg.strip_prefix("--validate-background=") {
            cfg.validate_background = Some(PathBuf::from(v));
        } else if let Some(v) = arg.strip_prefix("--theme=") {
            cfg.theme = Some(v.to_string());
        } else if let Some(v) = arg.strip_prefix("--time=") {
            cfg.time = Some(v.to_string());
        } else if let Some(v) = arg.strip_prefix("--lat=") {
            cfg.lat = v.parse().unwrap_or(cfg.lat);
        } else if let Some(v) = arg.strip_prefix("--lon=") {
            cfg.lon = v.parse().unwrap_or(cfg.lon);
        } else if let Some(v) = arg.strip_prefix("--tz=") {
            cfg.tz = v.parse().unwrap_or(cfg.tz);
        } else if let Some(v) = arg.strip_prefix("--background=") {
            cfg.background = Some(v.to_string());
        } else if let Some(v) = arg.strip_prefix("--animal=") {
            cfg.species = Some(v.to_string());
        } else if let Some(v) = arg.strip_prefix("--species=") {
            cfg.species = Some(v.to_string());
        } else if let Some(v) = arg.strip_prefix("--variant=") {
            cfg.variant = Some(v.to_string());
        } else if let Some(v) = arg.strip_prefix("--coat=") {
            cfg.variant = Some(v.to_string());
        } else if let Some(v) = arg.strip_prefix("--cast=") {
            cfg.cast_spec = Some(v.to_string());
        } else if let Some(v) = arg.strip_prefix("--behavior=") {
            cfg.behavior = Some(v.to_string());
        } else if let Some(v) = arg.strip_prefix("--toss=") {
            let p: Vec<&str> = v.split(',').collect();
            if p.len() == 2 {
                if let (Ok(x), Ok(z)) = (p[0].parse(), p[1].parse()) {
                    cfg.toss = Some((x, z));
                }
            }
        } else if let Some(v) = arg.strip_prefix("--seed=") {
            cfg.seed = v.parse().unwrap_or(1);
        } else if let Some(v) = arg.strip_prefix("--weather=") {
            cfg.weather = Some(v.to_string());
        } else if let Some(v) = arg.strip_prefix("--sim=") {
            cfg.sim = v.parse().unwrap_or(0.0);
        } else if let Some(v) = arg.strip_prefix("--size=") {
            let parts: Vec<&str> = v.split('x').collect();
            if parts.len() == 2 {
                if let (Ok(c), Ok(r)) = (parts[0].parse(), parts[1].parse()) {
                    cfg.size = Some((c, r));
                }
            }
        }
    }
    cfg
}

fn build_cast_items(cfg: &Config, reg: &CharacterRegistry, default_sp: &str) -> Vec<CastItem> {
    if let Some(spec) = &cfg.cast_spec {
        let mut parsed = Vec::new();
        for token in spec.split(',').take(6) {
            let mut parts = token.trim().split(':');
            let sp = parts.next().unwrap_or("").to_lowercase();
            let Some(meta) = reg.get(&sp) else { continue };
            let vr = parts
                .next()
                .map(|s| s.to_lowercase())
                .filter(|v| meta.variants.iter().any(|mv| mv == v))
                .unwrap_or_else(|| meta.default_variant.clone());
            parsed.push((sp, vr));
        }
        if !parsed.is_empty() {
            let n = parsed.len();
            return parsed
                .into_iter()
                .enumerate()
                .map(|(i, (sp, vr))| CastItem {
                    species: sp,
                    variant: Some(vr),
                    size: if n == 1 { 1.0 } else { 0.94 + (i % 2) as f64 * 0.08 },
                    x: if n == 1 {
                        0.78
                    } else {
                        0.26 + ((i as f64 + 0.5) / n as f64) * 0.48
                    },
                    z: if n == 1 {
                        0.6
                    } else {
                        0.5 + (i as f64 / (n - 1) as f64) * 0.22
                    },
                    heading: if i % 2 == 0 {
                        0.22
                    } else {
                        std::f64::consts::PI - 0.22
                    },
                    behavior: cfg.behavior.clone(),
                    collar: None,
                })
                .collect();
        }
    }

    let species = cfg
        .species
        .as_deref()
        .filter(|s| reg.get(s).is_some())
        .unwrap_or(default_sp)
        .to_string();
    let Some(meta) = reg.get(&species) else {
        return Vec::new();
    };
    let variant = cfg
        .variant
        .as_deref()
        .filter(|v| meta.variants.iter().any(|mv| mv == v))
        .unwrap_or(&meta.default_variant)
        .to_string();

    vec![CastItem {
        species,
        variant: Some(variant),
        size: 1.0,
        x: 0.78,
        z: 0.6,
        heading: std::f64::consts::PI - 0.22,
        behavior: cfg.behavior.clone(),
        collar: None,
    }]
}

fn main() -> io::Result<()> {
    if std::env::args().any(|a| a == "--help" || a == "-h") {
        println!(
            "ascii-engine — data-driven 3D SDF ASCII scene engine\n\n\
             USAGE: ascii-engine [options]\n\n\
             DATA OPTIONS:\n\
             \x20 --zoo=PATH                     load ascii-zoo pack or directory\n\
             \x20 --animal-file=PATH             load a custom AnimalSpecV1 JSON\n\
             \x20 --background-file=PATH         load a custom BackgroundSpecV1 JSON\n\
             \x20 --validate-animal=PATH         validate AnimalSpecV1 JSON and exit\n\
             \x20 --validate-background=PATH     validate BackgroundSpecV1 JSON and exit\n\
             \x20 --list                         list loaded animals and backgrounds\n\n\
             SCENE OPTIONS:\n\
             \x20 --animal=ID                    animal species (alias: --species)\n\
             \x20 --variant=ID                   variant / coat color (alias: --coat)\n\
             \x20 --cast=sp:var,sp:var           multi-animal cast\n\
             \x20 --background=ID                background plugin ID\n\
             \x20 --theme=auto|morning|day|sunset|night|light\n\
             \x20 --time=HH:MM                   pin local clock\n\
             \x20 --weather=auto|clear|cloudy|rain|snow\n\
             \x20 --lat= --lon= --tz=            custom location\n\
             \x20 --size=COLSxROWS               explicit grid size\n\
             \x20 --still [--plain] [--dog] [--behavior=trot|sit|nap|sniff|stretch|hop|zoomies]\n\
             \x20 --toss=x,z --sim=SECONDS       scripted ball toss\n\n\
             KEYS: q/Esc quit, t theme, w weather, R refresh weather, v visitor, a next animal, b next bg\n\
             MOUSE: click ground to toss ball, click animal to pet"
        );
        return Ok(());
    }

    let cfg = parse_args();

    if let Some(p) = &cfg.validate_animal {
        match load_animal_file(p) {
            Ok(spec) => {
                println!("valid AnimalSpecV1: {} ({:?})", spec.id, spec.variant_order);
                return Ok(());
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    if let Some(p) = &cfg.validate_background {
        match load_background_file(p) {
            Ok(spec) => {
                println!("valid BackgroundSpecV1: {} (layers={})", spec.id, spec.layers.len());
                return Ok(());
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }

    if cfg.weather_report {
        match weather::fetch(cfg.lat, cfg.lon) {
            Some(w) => println!("live kind={:?} cloud={:.2} temp={:?}", w.kind, w.cloud, w.temp),
            None => println!("fetch failed"),
        }
        return Ok(());
    }

    let mut bg_reg = BackgroundRegistry::new();
    let mut char_reg = CharacterRegistry::new();

    if let Some(dir) = &cfg.zoo_dir {
        if let Err(e) = load_zoo_directory(dir, &mut bg_reg, &mut char_reg) {
            eprintln!("error loading --zoo={}: {e}", dir.display());
            std::process::exit(1);
        }
    } else if let Some(dir) = find_default_zoo_dir() {
        if let Err(e) = load_zoo_directory(&dir, &mut bg_reg, &mut char_reg) {
            eprintln!("warning: could not load default zoo {}: {e}", dir.display());
        }
    }

    let mut last_loaded_animal: Option<String> = None;
    for path in &cfg.animal_files {
        match load_animal_file(path) {
            Ok(spec) => {
                last_loaded_animal = Some(spec.id.clone());
                register_animal_spec(&mut char_reg, spec);
            }
            Err(e) => {
                eprintln!("error loading {}: {e}", path.display());
                std::process::exit(1);
            }
        }
    }

    let mut last_loaded_bg: Option<String> = None;
    for path in &cfg.background_files {
        match load_background_file(path) {
            Ok(spec) => {
                last_loaded_bg = Some(spec.id.clone());
                register_background_spec(&mut bg_reg, spec);
            }
            Err(e) => {
                eprintln!("error loading {}: {e}", path.display());
                std::process::exit(1);
            }
        }
    }

    if cfg.list {
        println!("Animals ({}):", char_reg.list().len());
        for a in char_reg.list() {
            println!(
                "  {:<12} [{}] variants: {} (default={}) behaviors: {}",
                a.id,
                a.label,
                a.variants.join(", "),
                a.default_variant,
                a.behaviors.join(", ")
            );
        }
        println!("Backgrounds ({}):", bg_reg.list().len());
        for b in bg_reg.list() {
            println!("  {:<12} [{}]", b.id, b.label);
        }
        return Ok(());
    }

    if char_reg.list().is_empty() || bg_reg.list().is_empty() {
        eprintln!(
            "No animals or backgrounds registered. Pass --zoo=PATH or --animal-file=... --background-file=... (or set ASCII_ZOO_DIR)."
        );
        std::process::exit(1);
    }

    let default_bg = if cfg.dog_only {
        "blank"
    } else if let Some(b) = &cfg.background {
        b.as_str()
    } else if let Some(b) = &last_loaded_bg {
        b.as_str()
    } else if bg_reg.get("outdoor").is_some() {
        "outdoor"
    } else {
        &bg_reg.list()[0].id
    };
    let bg_id = bg_reg
        .get(default_bg)
        .map(|m| m.id.clone())
        .unwrap_or_else(|| bg_reg.list()[0].id.clone());

    let bg_cfg = BackgroundConfig {
        theme: cfg.theme.clone(),
        time: cfg.time.clone(),
        lat: cfg.lat,
        lon: cfg.lon,
        tz: cfg.tz,
        weather: cfg.weather.clone(),
        bg_style: if cfg.dog_only { "none" } else { "scenic" }.to_string(),
        skip_live_weather: cfg.still,
        still: cfg.still,
    };

    let background = bg_reg
        .create(&bg_id, &bg_cfg)
        .expect("background registered");

    if std::env::var("ASCII_ENGINE_DEBUG_LIGHT")
        .or_else(|_| std::env::var("ASCII_SHIBA_DEBUG_LIGHT"))
        .is_ok()
    {
        if let Some(info) = background.debug_info() {
            eprintln!("{info}");
        }
    }

    let (cols, rows) = match cfg.size {
        Some(s) => s,
        None => match terminal::size() {
            Ok((c, r)) => (c as usize, r as usize),
            Err(_) => (100, 40),
        },
    };
    let (mut cols, mut rows) = (cols.max(20), rows.max(8));

    let default_sp = last_loaded_animal
        .as_deref()
        .or_else(|| char_reg.get("shiba").map(|m| m.id.as_str()))
        .unwrap_or(&char_reg.list()[0].id);

    let cast_items = build_cast_items(&cfg, &char_reg, default_sp);
    let day_phase = background.day_phase().to_string();
    let mut actors = Vec::new();
    for (idx, item) in cast_items.iter().enumerate() {
        if let Some(mut actor) = char_reg.create(&item.species, idx, item) {
            actor.apply_seed(cfg.seed);
            if let Ok(v) = std::env::var("ASCII_ENGINE_ACTOR_TIME")
                .or_else(|_| std::env::var("ASCII_SHIBA_ACTOR_TIME"))
            {
                if let Ok(t) = v.parse() {
                    actor.set_actor_time(t);
                }
            }
            if item.behavior.is_none() && day_phase == "night" {
                actor.set_behavior_still("nap");
            }
            actors.push(actor);
        }
    }

    let mut engine = SceneEngine::new(background, actors, char_reg);

    if let Some((x, z)) = cfg.toss {
        engine.toss_ball(x, z);
        let steps = (cfg.sim.max(0.1) * 30.0) as usize;
        for _ in 0..steps {
            engine.step_actors_only(1.0 / 30.0, cols, rows);
        }
    } else if let Some(b) = &cfg.behavior {
        for a in &mut engine.actors {
            a.set_behavior_still(b);
        }
    } else {
        for _ in 0..90 {
            engine.step_actors_only(1.0 / 30.0, cols, rows);
        }
    }

    let mut grid = Grid::new(cols, rows);
    engine.render_to_grid(&mut grid);

    if cfg.still {
        let mut out = String::new();
        if cfg.plain {
            plain_frame(&grid, &mut out);
        } else {
            full_frame(&grid, &mut out, engine.background.clear_color());
        }
        print!("{out}");
        return Ok(());
    }

    let mut stdout = io::stdout();
    terminal::enable_raw_mode()?;
    stdout.write_all(b"\x1b[?7l")?;
    execute!(
        stdout,
        terminal::EnterAlternateScreen,
        cursor::Hide,
        event::EnableMouseCapture,
        terminal::Clear(terminal::ClearType::All)
    )?;

    let mut prev = Grid::new(cols, rows);
    let mut buf = String::new();
    full_frame(&grid, &mut buf, engine.background.clear_color());
    stdout.write_all(buf.as_bytes())?;
    stdout.flush()?;
    prev.cells.clone_from_slice(&grid.cells);

    let mut last = Instant::now();
    let bg_ids: Vec<String> = bg_reg.list().iter().map(|m| m.id.clone()).collect();

    loop {
        if event::poll(Duration::from_millis(8))? {
            match event::read()? {
                Event::Key(k) => match k.code {
                    KeyCode::Char('q') | KeyCode::Esc => break,
                    KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => break,
                    KeyCode::Char('t') => {
                        if engine.background.on_cycle_theme() {
                            engine.render_to_grid(&mut grid);
                            buf.clear();
                            full_frame(&grid, &mut buf, engine.background.clear_color());
                            stdout.write_all(buf.as_bytes())?;
                            stdout.flush()?;
                            prev.cells.clone_from_slice(&grid.cells);
                        }
                    }
                    KeyCode::Char('v') => {
                        engine.trigger_visitor(None);
                    }
                    KeyCode::Char('w') => {
                        let _ = engine.background.on_cycle_weather();
                    }
                    KeyCode::Char('R') => {
                        engine.background.on_refresh_weather();
                    }
                    KeyCode::Char('a') => {
                        let list = engine.registry().list();
                        if !list.is_empty() {
                            let cur = engine.hero_species().to_string();
                            let pos = list.iter().position(|m| m.id == cur).unwrap_or(0);
                            let next_id = list[(pos + 1) % list.len()].id.clone();
                            engine.switch_hero_species(&next_id, None);
                        }
                    }
                    KeyCode::Char('b') => {
                        if !bg_ids.is_empty() {
                            let cur = engine.background.id().to_string();
                            let pos = bg_ids.iter().position(|id| id == &cur).unwrap_or(0);
                            let next_id = &bg_ids[(pos + 1) % bg_ids.len()];
                            if let Some(new_bg) = bg_reg.create(next_id, &bg_cfg) {
                                engine.set_background(new_bg);
                                engine.render_to_grid(&mut grid);
                                buf.clear();
                                full_frame(&grid, &mut buf, engine.background.clear_color());
                                stdout.write_all(buf.as_bytes())?;
                                stdout.flush()?;
                                prev.cells.clone_from_slice(&grid.cells);
                            }
                        }
                    }
                    _ => {}
                },
                Event::Mouse(m) => match m.kind {
                    MouseEventKind::Down(MouseButton::Left) => {
                        engine.handle_click(m.column as usize, m.row as usize, cols, rows);
                    }
                    MouseEventKind::Moved => {
                        engine.set_pointer(Some((
                            m.column as f64 / cols as f64,
                            m.row as f64 / rows as f64,
                        )));
                    }
                    _ => {}
                },
                Event::Resize(w, h) => {
                    cols = w.max(20) as usize;
                    rows = h.max(8) as usize;
                    grid = Grid::new(cols, rows);
                    prev = Grid::new(cols, rows);
                    engine.render_to_grid(&mut grid);
                    buf.clear();
                    full_frame(&grid, &mut buf, engine.background.clear_color());
                    stdout.write_all(buf.as_bytes())?;
                    stdout.flush()?;
                    prev.cells.clone_from_slice(&grid.cells);
                    last = Instant::now();
                }
                _ => {}
            }
        }

        if last.elapsed() >= Duration::from_millis(33) {
            let dt = last.elapsed().as_secs_f64();
            engine.step(dt, cols, rows);
            engine.render_to_grid(&mut grid);
            buf.clear();
            diff_frame(&grid, &prev, &mut buf);
            if !buf.is_empty() {
                stdout.write_all(buf.as_bytes())?;
                stdout.flush()?;
                prev.cells.clone_from_slice(&grid.cells);
            }
            last = Instant::now();
        }
    }

    stdout.write_all(b"\x1b[?7h")?;
    execute!(
        stdout,
        event::DisableMouseCapture,
        cursor::Show,
        terminal::LeaveAlternateScreen,
        terminal::Clear(terminal::ClearType::All)
    )?;
    terminal::disable_raw_mode()?;
    Ok(())
}
