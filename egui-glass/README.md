# egui-glass

Apple-style **Liquid Glass** for [egui](https://github.com/emilk/egui) 0.33, drawn with
`egui_glow`. The glass:

- bends what is behind it at its curved edge (refraction),
- blurs it,
- splits its colors a little at the edge (dispersion),
- boosts its saturation and tints it,
- has a bright rim that catches the light,
- and casts a soft shadow.

Where real glass can't draw, you get a flat fallback from the same calls.

## Using it

Install it once at startup, with eframe's GL context:

```rust,ignore
eframe::run_native("app", options, Box::new(|cc| {
    egui_glass::install(&cc.egui_ctx, cc.gl.clone());
    Ok(Box::new(App::default()))
}));
```

`paint` puts glass behind content. Paint the content on it after:

```rust,ignore
egui_glass::paint(ui.painter(), rect, radius, &Material::REGULAR);
ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Hello", font, color);
```

`show` puts a whole frame on glass. For popups, windows and modals, pass `Frame::NONE` to the
container and wrap its contents:

```rust,ignore
egui::Window::new("Settings").frame(Frame::NONE).show(ctx, |ui| {
    egui_glass::show(ui, Frame::window(&ctx.style()), &Material::THICK, |ui| {
        ui.label("On glass");
    });
});
```

`set_enabled(ctx, false)` turns real glass off. `is_active` says whether it draws, and
`quality` how.

`panel` is glass for large surfaces that repaint often, such as terminal panes. It is a plain
mesh: it never reads the framebuffer, so what is behind shows through its tint unblurred (let
the OS blur a see-through window). It draws the tint, body, glow, top highlight, two-tone rim,
shadow and corners, and ignores refraction, blur, dispersion, saturation and magnification. It
needs no GL, and draws a flat look after `set_enabled(ctx, false)`:

```rust,ignore
egui_glass::panel(ui.painter(), rect, radius, &Material::PANEL);
```

A `Material` holds the optical settings. These are the presets:

| Preset    | For |
|-----------|-----|
| `REGULAR` | Controls and bars. Readable over any content. |
| `CLEAR`   | Controls over photos and video. Stays transparent. |
| `THICK`   | Menus, sheets, windows and panels. Deeper shadow. |
| `PANEL`   | Panes, drawn with `panel`: a dark frosted tint that keeps text readable. |
| `CONTROL` | Controls over panes: thinner and clearer, with a luminous body. |
| `LENS`    | Round buttons: `CONTROL` that magnifies and bends more. |
| `SHEET`   | Dialogs and popups: `THICK` with the body, highlight and two-tone rim. |
| `SELECTED` | The selected item of a segmented control on a `PANEL` surface: clear and lighter, with a crisp rim. |

Over dark content, clear glass shows little but its rim. These fields make it read as glass:

| Field              | Adds |
|--------------------|------|
| `body`             | A white lift over the whole face. |
| `glow`             | A soft glow just inside the outline. |
| `highlight`        | A white gradient from the top edge. |
| `highlight_height` | The fraction of the height where the highlight is gone. |
| `rim_far`          | The rim's strength away from the light: below 1, a two-tone rim. |
| `magnify`          | Magnification of the backdrop (`paint` and `show` only). |

Every field is public, so start from a preset and change what you need. `tinted` colors it:

```rust,ignore
let mat = Material::REGULAR.tinted(Color32::from_rgba_unmultiplied(0, 122, 255, 80));
```

## How it works

Each glass element adds a paint callback. It:

1. copies the region behind the glass (`blit_framebuffer`),
2. downsamples it with dual-Kawase passes into a chain of half-size levels,
3. shades a squircle with one quad: a lens displacement of `1 - sqrt(1 - u²)` along the edge
   normal, R/G/B dispersion, blur taken from two neighbouring levels, vibrance, tint, the rim
   and the shadow. The output is premultiplied.

There are two quality levels:

- `Quality::Mobile`, picked on OpenGL ES: half-resolution capture, 3 levels, single-tap
  dispersion, and one capture shared by glass that is close together.
- `Quality::Desktop`: full-resolution capture and 5 levels.

The shaders are GLSL ES 3.00, prefixed with `#version 300 es`, or on desktop `#version 140`,
`150` or `330 core` after the driver's GLSL version. If the
GL context is lost, the new one is noticed and the GL objects are rebuilt.

It draws the flat fallback when:

- there is no GL context,
- the context is GLES 2 or GL 2.1,
- the app renders with wgpu (as on iOS),
- a shader fails to compile (logged once),
- or `set_enabled(false)` was called.

## Features

`glow` is on by default. Without it, only the fallback draws.

## Demo

A moving backdrop, a pill of glass to drag around, and a slider for every setting:

```sh
cargo run -p egui-glass --example demo --release
```

## Snapshots

`snapshot` draws nex's glass look offscreen and writes PNGs, to see and tune it on a machine
with no display. It needs Linux with Mesa's EGL (`libegl-mesa0`).

```sh
cargo run -p egui-glass --example snapshot -- <out-dir> [scene]
```

Each scene is drawn for a desktop (OpenGL 3.3) and a phone (OpenGL ES 3.0), over a generated
wallpaper that the tool blurs as the OS would:

| Scene           | Shows |
|-----------------|-------|
| `scene1`        | Tabs, sidebar, two panes and a toast over a blurred, colorful wallpaper. |
| `scene2`        | The same over a dark, busy, sharp wallpaper: the worst case for reading. |
| `scene3`        | The keyboard lens, plain, armed and talking. |
| `before-scene1` | Scene 1 as nex looked before the panes were glass, to compare. |

## Credits

The glass optics are ported from rust-glass by MasterKPG
(<https://github.com/MasterKPG/rust-glass>), MIT OR Apache-2.0: its `glass.wgsl`,
`common.wgsl` and `blur.wgsl` shaders and the `Material` presets. No code is copied; its
wgpu renderer isn't used.

## License

MIT.
