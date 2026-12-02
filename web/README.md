# web/

The converter page and the browser player (docs/PLAN.md, M8), taken over from WarioLand3Recomp and
TechnoMageRecomp:

- `index.html`, `app.js`, `worker.js`: the player picks their dump (or a zip holding it); the worker identifies
  and converts it (`rc-web`), offers a package for every system of `platforms.json`, or stores the game in the
  browser (OPFS) to play it here. There is no ROM download: the game is Nintendo's.
- The **colour pack** is fetched by the page itself from the URL the manifest pins (its host allows CORS),
  checked by SHA-256 and kept in OPFS beside the dump; or the player picks a `.vbcp`.
- `play.html`, `play.js`, `player.js`: the runtime module (`vbwarioland-web`, JSPI at each frame), the
  renderer module (`rc-render` with wgpu on WebGPU or WebGL2), keyboard, gamepads, touch, tilt from
  `DeviceOrientationEvent` or the mouse, an `AudioWorklet`, the cartridge RAM in OPFS.

Nothing of the game, and no colour pack, is ever part of the site.
