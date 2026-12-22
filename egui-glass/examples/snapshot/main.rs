//! Writes PNGs of nex's Liquid Glass look without a display, so it can be seen and tuned on a
//! headless machine: egui, egui_glow and egui-glass draw into an offscreen EGL pbuffer (Mesa's
//! surfaceless platform), and the see-through result is put over a stand-in wallpaper on the
//! CPU, which also does the blur the OS would.
//!
//! ```sh
//! cargo run -p egui-glass --example snapshot -- <out-dir> [scene]
//! cargo run --release -p egui-glass --example snapshot -- --check
//! cargo run --release -p egui-glass --example snapshot -- --bench [frames]
//! ```
//!
//! `--check` renders several frames on one context, on real GL, and checks the cross-frame reuse
//! of glass: repainting unchanged glass captures nothing and draws the same pixels (`still`), a
//! change under settled glass captures again and draws exactly what a fresh render draws
//! (`blink`), glass turned off never builds the GL programs (`lazy`), glass that is moving (a
//! glide) captures every glass every frame and reuses nothing (`moving`) and may differ from a
//! fresh render by up to 2 per channel, as on main (the scratch chain's textures only grow; the number of differing
//! bytes is printed), but once it holds still it draws exactly a fresh render's pixels with no
//! captures (`glide`). Two glasses painted back to back make one capture between them on the
//! phone, sliding and held, and one each on the desktop (`runs`). It prints `ok` or `FAIL` per check and fails if any did.
//! `--bench` times a repaint of each scene with unchanged glass (default 120 frames; median and
//! 90th percentile in ms, and backdrop captures and reuses per frame).
//!
//! Every scene is written twice, `<scene>-desktop.png` (OpenGL 3.3, `Quality::Desktop`) and
//! `<scene>-phone.png` (OpenGL ES 3.0, `Quality::Mobile`): `scene1` (panes over a blurred
//! wallpaper), `scene2` (over a busy, sharp one), `scene3` (the keyboard lens),
//! `glide` (a tab switch frozen mid-glide: two sheets with glass notices, moved and faded) and
//! `before-scene1` (the look before panes were glass).
//!
//! The files, one job each. Start with `main.rs`'s `run`, then `scenes.rs`.
//!
//! - `cli.rs`: the command line
//! - `offscreen.rs`: the EGL pbuffer context
//! - `session.rs`: a device, and the egui+glow session that draws frames on it
//! - `image.rs`: RGBA images, the OS's blur and compositing done on the CPU, PNG writing
//! - `wallpaper.rs`: the stand-in wallpapers
//! - `scenes.rs`: what is drawn
//! - `checks.rs`: `--check`
//! - `bench.rs`: `--bench`

mod bench;
mod checks;
mod cli;
mod image;
mod offscreen;
mod scenes;
mod session;
mod wallpaper;

use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use crate::cli::{Command, USAGE};
use crate::image::{box_blur, over, write_png};
use crate::scenes::{FROZEN, SCENES, Scene};
use crate::session::{DEVICES, render};

pub(crate) type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn run(out: &Path, only: Option<&str>) -> Result<()> {
    let scenes: Vec<Scene> = SCENES.into_iter().filter(|s| only.is_none_or(|name| name == s.name)).collect();
    if scenes.is_empty() {
        let names = SCENES.map(|s| s.name).join(", ");
        return Err(format!("no scene '{}'; the scenes are {names}", only.unwrap_or_default()).into());
    }
    fs::create_dir_all(out)?;
    for scene in scenes {
        for device in &DEVICES {
            let window = render(device, scene.draw, FROZEN)?;
            let mut image = (scene.wallpaper)(window.width, window.height);
            if scene.blurred {
                box_blur(&mut image, device.blur);
            }
            over(&window, &mut image);
            let path = out.join(format!("{}-{}.png", scene.name, device.name));
            write_png(&path, &image)?;
            println!("{}", path.display());
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = cli::parse(&args) else {
        eprintln!("{USAGE}");
        return ExitCode::FAILURE;
    };
    let result = match command {
        Command::Check => checks::check().map(|passed| if passed { ExitCode::SUCCESS } else { ExitCode::FAILURE }),
        Command::Bench { frames } => bench::bench(frames).map(|()| ExitCode::SUCCESS),
        Command::Render { out, scene } => run(&out, scene.as_deref()).map(|()| ExitCode::SUCCESS),
    };
    result.unwrap_or_else(|err| {
        eprintln!("snapshot: {err}");
        ExitCode::FAILURE
    })
}
