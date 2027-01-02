//! Scrollable world map viewer for Bad Blood (1990) DOS assets.

use bb_assets::gamedir::GameDir;
use bb_assets::map::{WorldMap, MAP_PIXELS};
use bb_assets::palette::Palette;
use bb_assets::water::WaterAnim;
use sdl2::event::Event;
use sdl2::keyboard::{Keycode, Scancode};
use sdl2::pixels::PixelFormatEnum;
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

const VIEW_W: usize = 640;
const VIEW_H: usize = 400;

fn run() -> Result<(), String> {
    let mut game_dir: Option<PathBuf> = None;
    let mut layer: u8 = 0;
    let mut cam_x: i32 = 30 * 128;
    let mut cam_y: i32 = 30 * 128;
    let mut screenshot: Option<PathBuf> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--game-dir" => game_dir = Some(PathBuf::from(args.next().ok_or("--game-dir requires a path")?)),
            "--map" => layer = args.next().ok_or("--map requires 0..=2")?.parse().map_err(|_| "invalid --map")?,
            "--pos" => {
                let s = args.next().ok_or("--pos requires X,Y")?;
                let (xs, ys) = s.split_once(',').ok_or("--pos must be X,Y")?;
                cam_x = xs.parse().map_err(|_| "invalid X")?;
                cam_y = ys.parse().map_err(|_| "invalid Y")?;
            }
            "--screenshot" => screenshot = Some(PathBuf::from(args.next().ok_or("--screenshot requires a path")?)),
            "--help" | "-h" => {
                println!("bbview [--game-dir PATH] [--map 0|1|2] [--pos X,Y] [--screenshot OUT.png]");
                return Ok(());
            }
            other => return Err(format!("unrecognized argument: {other}")),
        }
    }

    let dir = GameDir::discover(game_dir.as_deref()).map_err(|e| e.to_string())?;
    let pal = Palette::from_lzw(&dir.read_file("VPAL.C00").map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let mut maps = [WorldMap::load(&dir, 0).map_err(|e| e.to_string())?, WorldMap::load(&dir, 1).map_err(|e| e.to_string())?, WorldMap::load(&dir, 2).map_err(|e| e.to_string())?];
    let mut cur = (layer as usize).min(2);
    let mut water = WaterAnim::load(&dir).unwrap_or_default();
    water.apply(&mut maps);
    let mut rgb = vec![0u8; VIEW_W * VIEW_H * 3];

    if let Some(out) = screenshot {
        maps[cur].render_viewport_rgb(&pal, cam_x, cam_y, &mut rgb, VIEW_W, VIEW_H, 0, 0, VIEW_W, VIEW_H);
        let f = File::create(&out).map_err(|e| e.to_string())?;
        let mut enc = png::Encoder::new(BufWriter::new(f), VIEW_W as u32, VIEW_H as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().map_err(|e| e.to_string())?;
        w.write_image_data(&rgb).map_err(|e| e.to_string())?;
        println!("Wrote {} ({}x{})", out.display(), VIEW_W, VIEW_H);
        return Ok(());
    }

    let sdl = sdl2::init().map_err(|e| e.to_string())?;
    let video = sdl.video().map_err(|e| e.to_string())?;
    let window = video.window("Bad Blood Map Viewer", VIEW_W as u32, VIEW_H as u32).position_centered().resizable().build().map_err(|e| e.to_string())?;
    let mut canvas = window.into_canvas().accelerated().present_vsync().build().map_err(|e| e.to_string())?;
    canvas.set_logical_size(VIEW_W as u32, VIEW_H as u32).map_err(|e| e.to_string())?;
    let creator = canvas.texture_creator();
    let mut tex = creator.create_texture_streaming(PixelFormatEnum::RGB24, VIEW_W as u32, VIEW_H as u32).map_err(|e| e.to_string())?;
    let mut events = sdl.event_pump().map_err(|e| e.to_string())?;

    'main: loop {
        for ev in events.poll_iter() {
            match ev {
                Event::Quit { .. } => break 'main,
                Event::KeyDown { keycode: Some(k), .. } => match k {
                    Keycode::Escape => break 'main,
                    Keycode::Num1 => cur = 0,
                    Keycode::Num2 => cur = 1,
                    Keycode::Num3 => cur = 2,
                    _ => {}
                },
                _ => {}
            }
        }
        let kb = events.keyboard_state();
        let step = if kb.is_scancode_pressed(Scancode::LShift) || kb.is_scancode_pressed(Scancode::RShift) { 24 } else { 8 };
        if kb.is_scancode_pressed(Scancode::Left) || kb.is_scancode_pressed(Scancode::A) {
            cam_x = (cam_x - step).max(0);
        }
        if kb.is_scancode_pressed(Scancode::Right) || kb.is_scancode_pressed(Scancode::D) {
            cam_x = (cam_x + step).min((MAP_PIXELS - VIEW_W) as i32);
        }
        if kb.is_scancode_pressed(Scancode::Up) || kb.is_scancode_pressed(Scancode::W) {
            cam_y = (cam_y - step).max(0);
        }
        if kb.is_scancode_pressed(Scancode::Down) || kb.is_scancode_pressed(Scancode::S) {
            cam_y = (cam_y + step).min((MAP_PIXELS - VIEW_H) as i32);
        }

        water.tick(&mut maps);
        maps[cur].render_viewport_rgb(&pal, cam_x, cam_y, &mut rgb, VIEW_W, VIEW_H, 0, 0, VIEW_W, VIEW_H);
        tex.update(None, &rgb, VIEW_W * 3).map_err(|e| e.to_string())?;
        canvas.clear();
        canvas.copy(&tex, None, None).map_err(|e| e.to_string())?;
        canvas.present();
        std::thread::sleep(Duration::from_millis(16));
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
