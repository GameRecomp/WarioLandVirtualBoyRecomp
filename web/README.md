# web/

The browser player's page (docs/PLAN.md, M8). `tools/build-web SITE` puts these files and the player module
(`pkg/`, from `games/vbwarioland-web` through wasm-bindgen) into a site; `.github/workflows/pages.yml`
publishes it.

| File | Job |
|------|-----|
| `index.html` | The setup (pick the dump, colour on or off, an own `.vbcp`), the canvas, the view menu, the touch buttons. |
| `player.js` | The page's logic, below. |
| `style.css` | The look; the touch buttons' layout. |

What `player.js` does:

- **Files**: the player picks the dump; it is checked against the manifest (`identify`) and kept in the
  browser's private storage (OPFS) with the save. Nothing is uploaded; the page needs a secure context
  (https or localhost).
- **Colour pack**: unless the player picked one, the page fetches it from the URL the manifest pins
  (`colorpack()`; the host allows CORS), checks its SHA-256 (`crypto.subtle`) and that it is the pinned file,
  and keeps it in OPFS. Without it, or with colour off, the game is red.
- **Loop**: `requestAnimationFrame`; the game runs a 20 ms frame (`Player.frame`) whenever 20 ms have passed
  (at most 100 ms caught up), and every animation frame is drawn with the tilt then (`Player.render`).
- **Input**: the keyboard (as natively: arrows, I J K L, X, Z, Q, W, Enter, Backspace; V the next view),
  gamepads (the Gamepad API's standard mapping, both sticks for both pads), touch buttons (shown with the first
  touch).
- **Tilt**: the mouse or pen held on the picture, or the device's orientation (`DeviceOrientationEvent`, with
  the permission iOS asks for on the Play button; relative to a rest position that follows slowly).
- **Sound**: an `AudioContext` at the VSU's rate with an `AudioWorklet` fed each frame's samples.
- **Saves**: when the game writes its cartridge RAM, stored in OPFS a second later.

Nothing of the game, and no colour pack, is ever part of the site.
