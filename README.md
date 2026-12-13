# pressUI

The `pressUI` **plugin** for [press](https://github.com/press-lang/press):
a declarative crystal-glass desktop UI (egui + egui-wgpu) that a press
program drives through plugin protocol v1 (`press-rs-lib` SDK,
[`PROTOCOL.md`](https://github.com/press-lang/press-rs-lib/blob/main/PROTOCOL.md)).

```press
def view()(
  (
    background(9, 14, 28, 0.96)@pressUI,
    panel("main", 32, 28, 780, 520, 34, 58, 96, 0.58)@pressUI,
    heading("pressUI", 68, 58, 420, 48, 210, 230, 255, 0.95)@pressUI,
    label("Declarative crystal glass", 70, 108, 420, 32, 150, 185, 220, 0.72)@pressUI,
    button("ok", "Continue", 70, 180, 190, 52, 42, 126, 190, 0.72)@pressUI
  )
)

window("pressUI", 860, 600)@pressUI
run("view")@pressUI
```

Coordinates are `(x, y, width, height)` in egui points; colors are
`(red, green, blue, alpha)` with RGB `0..=255` and alpha `0..=1`. The last
four color arguments may be omitted where an element inherits the theme.

## Functions

Declared in [`plugin.json`](plugin.json) (tag `pressUI`, protocol 1) and
implemented in [`src/lib.rs`](src/lib.rs):

| Function | Purpose |
|---|---|
| `window(title, width, height)` | Configure the native window |
| `background(r, g, b, a)` | Set the transparent backdrop |
| `theme(r, g, b, a)` | Set the default element color |
| `panel(id, x, y, w, h, rgba?)` | Add a crystal-glass panel |
| `heading(text, x, y, w, h, rgba?)` | Add a large title |
| `label(text, x, y, w, h, rgba?)` | Add body text |
| `number(value, x, y, w, h, rgba?)` | Add formatted numeric text; returns the (clamped/previous) value |
| `button(id, text, x, y, w, h, rgba?)` | Add a button; returns its click state |
| `text_input(id, initial, x, y, w, h, rgba?)` | Add an editable text field; returns its string |
| `slider(id, initial, min, max, x, y, w, h, rgba?)` | Add a numeric slider; returns the value |
| `checkbox(id, text, initial, x, y, w, h, rgba?)` | Add a checkbox; returns its state |
| `progress(value, x, y, w, h, rgba?)` | Add a `0..=1` progress indicator |
| `separator(x, y, w, h, rgba?)` | Add a separator rule |
| `store(key, value)` / `load(key, default)` | Persist numeric state between frames |
| `quit()` | Close the application |
| `run("view")` | Start the event loop (timeout: `none`); `PRESS_UI_HEADLESS=1` runs one frame and exits (CI/containers) |

A UI is a zero-argument view function: it describes the current frame each
time it is called, while the runtime preserves control state (clicks,
numbers, text) between frames. Interactive surfaces have four outward-
sloping crystal facets; the WGSL shader in [`src/crystal.wgsl`](src/crystal.wgsl)
refracts a directional light field through each facet with slight
per-channel dispersion.

## Build & install

```bash
cargo build --release
cp target/release/pressui-plugin bin/pressui-plugin
```

Then install and pin it with `rho manage` (interactive TUI; see the press
README): installing is an explicit, staged, handshaked action — `rho build`
never installs plugins itself. [`plugin.json`](plugin.json) declares
`executable: bin/pressui-plugin`, so `bin/` must hold that binary (gitignored).

## Layout

- `src/lib.rs` — widget handlers, frame runtime, eframe/wgpu event loop
- `src/glass.rs` — crystal-glass surface rendering
- `src/crystal.wgsl` — facet refraction shader
- `src/main.rs` — plugin executable entry point (`press_plugin::cli`)
- `plugin.json` — manifest rho validates, pins (`press-plugins.json`), and
  installs; handshake must agree with the binary's tag/version/protocol

## Ecosystem

- [press](https://github.com/press-lang/press) — compiler + `rho` (host)
- [press-rs-lib](https://github.com/press-lang/press-rs-lib) — `press-plugin`
  SDK implementing protocol v1 (this plugin's dependency, via path)
- [press-test](https://github.com/press-lang/press-test) — end-to-end suite;
  `pressui-demo/` exercises every `@pressUI` call

> Status note: a second `pressui` crate also exists inside the press repo
> (`press/pressui/`, a built-in staticlib). Which is canonical per
> consumption mode is decision **D4** in
> `press-optimisation-and-improvement-plan.md`; until it is taken, this
> repo is the plugin consumption mode and `press/pressui/` is the built-in.

## Licence

No root `LICENSE` file in this repo yet. Dependency licence texts are
collected in [`license/`](license/) (`INDEX.md` →
crate → version → SPDX → verbatim texts; regenerate after any `Cargo.lock`
change with `python3 license/tools/generate_licenses.py`, CI:
`--check`). Re-running that generator will also need a `license = `
field decision here — see `license/README.md`.
