# web/

The browser site (docs/PLAN.md, M8): one start page for every system, as WarioLand3Recomp's, and the
player. `tools/build-web SITE [TEMPLATES]` puts these files, the player module (`pkg/`, from
`games/vbwarioland-web` through wasm-bindgen), the converter module (`rc_web.wasm`), their licences (`LICENSES.txt`), `platforms.json` and the
templates of every system offered into a site; `.github/workflows/pages.yml` builds the templates from the
same commit (`templates.yml`) and publishes it.

| File | Job |
|------|-----|
| `index.html`, `app.js` | The start page: the dump (and, if wanted, an own `.vbcp`), a button for every system `platforms.json` switches on. |
| `worker.js` | The converter (`rc_web.wasm`: rc-convert and Cranelift) in a worker. |
| `play.html`, `player.js` | The player: the canvas, the bar (full screen, settings, back), the settings dialog, the touch buttons. |
| `code.js` | The game's code module (`rc-emit-wasm`) put into the player module's function table. |
| `style.css` | The look; the touch buttons' layout. |

What the start page does:

- **Files**: the player picks the dump; it is checked against the manifest (`identify`) and kept in the
  browser's private storage (OPFS). Nothing is uploaded; the page needs a secure context (https or
  localhost).
- **Colour pack**: always (no choice: every package and the browser carry it; the original red and black
  and white are settings in the game). Unless the player picked one, the page fetches it from the URL the manifest pins (`colorpack()`; the host allows CORS), checks its SHA-256
  (`crypto.subtle`) and that it is the pinned file, and keeps it in OPFS.
- **Systems**: Windows, Linux (both also ARM64), macOS, Android, iOS and the Nintendo Switch: the site's template for it
  (`templates/template-<system>.zip`, built from the same commit), the dump and the pack go to the worker, which
  makes the package with the game's code for that machine; the browser saves it (one .exe, an AppImage, a zip or an
  APK; macOS: an app bundle in a zip; iOS: an IPA; the Switch: a homebrew `.nro`). **Play in this browser** opens the player.

What the player does:

- **Code**: the game's code made as WebAssembly from the dump (`code_module`), else the interpreter.
- **Loop**: `requestAnimationFrame`; the game runs a 20 ms frame (`Player.frame`) whenever 20 ms have passed
  (at most 100 ms caught up), and every animation frame is drawn with the tilt then (`Player.render`). Fast
  forward (Tab, a gamepad's right trigger): 8 frames a picture, without their sound. Rewind (with its
  setting: R, a gamepad's left trigger, the touch button below L): a frame back each frame, silent.
- **Rumble** (with its setting): a gamepad's `vibrationActuator` (both motors), else `navigator.vibrate` once
  the screen was touched; not while fast forward runs.
- **Input**: the keyboard (as natively: arrows, I J K L, X, Z, Q, W, Enter, Backspace; V the next view),
  gamepads (the Gamepad API's standard mapping, both sticks for both pads), touch buttons.
- **Settings** (the bar, F1, Back and Start on a gamepad, or Start and Select on the touch buttons; the game waits while they are open): the
  render mode (2D, anaglyph, Cardboard, 3D), depth, the colours (colour, red, black and white; between colour
  and the others the page starts again), volume, the on-screen buttons (with the first touch, always, never),
  fast forward, the frames a second (`show_fps`: the game's and the display's, top left), smoothing, the
  music (instruments or the chip), pictures every other frame (half transparent or flickering), rewind, rumble, the developer tools (coins, lives, teleport). Kept in `localStorage`;
  the defaults as the window's settings file (smoothing and instruments on).
- **Tilt**: the mouse or pen held on the picture, or the device's orientation (`DeviceOrientationEvent`, with
  the permission iOS asks for on the Start button; relative to a rest position that follows slowly).
- **Sound**: an `AudioContext` at the VSU's rate with an `AudioWorklet` fed each frame's samples.
- **Saves**: when the game writes its cartridge RAM, the JSON save (`VBWarioLand.json`, as the window's)
  stored in OPFS a second later. "Save file" exports it, and imports a JSON save or another program's raw
  `.sav` (checked, made JSON; the game starts again).
- **The bar**: a sound switch (remembered), full screen, the settings, the save file, the way back; it hides
  after three seconds without the mouse. The canvas takes the screen's own pixels
  (`device-pixel-content-box`), so the browser never stretches the picture by a pixel.

Nothing of the game, and no colour pack, is ever part of the site.
