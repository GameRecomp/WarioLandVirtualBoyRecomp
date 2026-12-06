# Rendering: layers, depth and colour

<p align="center"><img src="../tools/icons/vbwarioland.svg" width="64" height="64" alt=""></p>

The Virtual Boy shows each eye a 384 × 224 picture in four shades of red. Its 3D effect is nothing but
horizontal offsets: the VIP draws a frame as up to 32 **worlds** (back to front, world 31 first), each placed
at `x − p` for the left eye and `x + p` for the right, `p` being the world's parallax; objects carry a
parallax each. This project keeps that structure all the way to the screen.

## The VIP's output: a scene of layers

`rc_hw::scene::Scene`, made by the VIP for the frame on display:

| Field | Meaning |
|-------|---------|
| `atlas` | 2048 × 2048 RGBA (shared through an `Arc`): the frame's layer pictures, packed in shelves |
| `atlas_rows` | the rows in use (the renderer uploads only those) |
| `quads` | back to front: a rectangle of the atlas, where it goes on screen with no parallax, its `parallax`, which eyes show it, the world it comes from |
| `background` | what shows where no layer does (the colour of `BKCOL`) |

How the VIP makes it (`rc_hw::vip`): it draws every world of a game frame **into an image of its own per eye**
(clipped to the screen), composites that image into the frame buffer and keeps it as a layer. So the layers
come from exactly the pixels the frame buffers get.

- **Normal and H-bias worlds**: the eye's window at `GX ∓ GP` shows the background from `MX ∓ MP` (plus the
  row's H-bias offset). The content's disparity is therefore `GP − MP`: the quad gets that parallax and sits at
  `GX ∓ MP`, so each eye lands where the hardware puts it. When both eyes' images are equal, one quad serves
  both.
- **Affine worlds**: per eye images (each row's parameters and its own `MP`), parallax `GP`.
- **Object worlds**: one 8 × 8 quad per object with its own parallax (`JP`), for the eyes it is on.
- **A frame the CPU wrote into the frame buffers itself** (or one whose layers did not fit the atlas): the two
  frame buffers as one quad per eye. When the CPU only changed some pixels after the VIP drew the frame
  (the intro writes a few at the top left in every other frame), the layers stay, with the changed pixels
  as one quad per eye over them (`Vip::cpu_drawn`; the VIP's frame buffers are kept per pair to compare);
  the frame buffers alone only when it changed more than half the picture. Without this, those frames lost
  their colours and the intro switched between colour and red every frame.
- **Per-eye pictures** (a left-only world beside a right-only partner) come out as one quad per eye; in the
  layers view only the left one shows, at its own depth **(open: a depth from their disparity)**.

Pixels are first kept as **tags** (`vip::tag`): drawn or not, the frame buffer value (0–3), and for pixels
from a character the character and its texel after flipping. They become colours when the frame is shown
(`Vip::scene`), only inside the quads, with the brightness registers in effect then:

- a frame buffer value's light level is 0, `BRTA`, `BRTB` or `BRTA + BRTB + BRTC`; the red is
  `min(255, 2 × level)` **(open: the scale against the hardware's LEDs, the column table and `REST`)**;
- a texel the colour pack paints takes the pack's colour times `level / brightest level seen for that value`,
  so fades darken the colours as they darken the red **(open: the pack's reference brightness)**.

`scene::compose(scene, eye)` is the reference picture of one eye. The VIP's unit tests check that it equals
the frame buffers for every world type, with parallax, H-bias, affine worlds and objects; `rc-render`'s test
checks the renderer against it at 1× on a real adapter.

## The renderer (`rc-render`, wgpu)

One render pipeline, one instanced quad per layer rectangle (the background first, as a solid quad); the
fragment shader reads the atlas texel for texel (`textureLoad`, no filtering) and discards alpha 0. Per pass
a uniform holds the shift a parallax unit causes and the eye mask. The pictures keep their proportions in the
target (black around them), or whole multiples (`integer_scale`).

**Cardboard** (`view = cardboard`): both eyes side by side, each in its half. A Cardboard viewer's lenses
bend lines outwards (pincushion), so the renderer draws the halves into a texture first and then bends
each half inwards around its middle (`lens.wgsl`, barrel): a point at distance r takes the picture from
r·(1 + 0.441·r² + 0.156·r⁴), the first Cardboard's coefficients, with r = 0.8 at a half's side edges;
beyond the picture it is black.

**Smoothing** (`smooth`, on by default; off: squares, the original): the fragment shader enlarges the texels by OmniScale
(SameBoy's shader, through WarioLand3Recomp's Rust port; its notice in `LICENSES/OmniScale.txt`) instead of
drawing squares. Each output pixel looks at its texel and the eight around it from the nearest corner, in the
quad's own texels only (the edge repeats), and draws the corner as the texel, a blend or an edge through it,
softened over one output pixel (`fwidth` of the texel coordinates); colours blend in linear light,
premultiplied, so smoothed edges blend over the layers behind. WarioLand3Recomp smooths cached 8 × 8 tiles on
the CPU; here the layers are whole worlds that change every frame, so the GPU does it as SameBoy does. A test
draws a staircase at 4×: blended corners, each side keeping its colour away from the edge. Views:

| View | Passes |
|------|--------|
| `2d` (default), `right` | one eye, shift ∓1 per parallax unit: exactly the hardware's picture |
| `anaglyph` | left eye into red, right eye into green and blue (pipelines with write masks), each as its brightest channel |
| `cardboard`, `cross-eyed` | both eyes, each in its own viewport (for a Cardboard viewer, with the lenses' correction, and free viewing) |
| `3d` | one picture from the middle (the layers view): each quad moved by `parallax × depth × tilt` on both axes |

(The names of before, `left`, `side-by-side` and `layers`, are read too.)

The **layers view** is the new way to see the game's depth on a flat screen: with tilt from a phone's gyro,
a gamepad's gyro or the mouse (right button held), far layers and near objects move apart as if looking past
them, as with parallax wallpapers. Tilt is the gyro's integral pulled back to the centre (`rc_platform::tilt`),
so the picture settles when the device is held still and drift never adds up.

**Per-eye pictures in the layers view**: a picture the game draws for the left eye alone (beside its own
right-eye drawing, as the title's figure) would sit at the world's parallax only. The VIP measures how
far apart the two drawings are (the horizontal shift that lays the most opaque pixels of the left one on
the right ones) and gives the quad `layers_shift`: in the layers view it sits midway between the eyes and
moves by half that disparity. The eyes' views never use it.

**Pacing**: the game runs at the VIP's 50 Hz; the window presents at the display's rate (FIFO). A game frame
is presented as many times as the display refreshes during its 20 ms, each time with the current tilt. The
browser does the same with `requestAnimationFrame`.

**Tilt sources**: natively the device's gyro (phones, tablets; axes by the display's orientation **(open:
checked on devices)**), a gamepad's gyro, or the mouse with the right button held; in the browser
`DeviceOrientationEvent` (relative to a rest position that follows slowly) or the mouse button held on the
picture. `RC_RENDER_SHOT` with `RC_TILT` draws a frame offscreen in any view and tilt (DEVELOPMENT.md).

**Overlay**: the touch buttons of the native shell (`rc_platform::touch`, laid out as on the browser page)
are discs in target pixels, drawn after the picture by a second pipeline with alpha blending
(`Renderer::draw_overlay`, a soft edge one pixel wide). They appear with the first touch; a held button is
brighter. `RC_TOUCH=x,y` adds them, with a finger at x, y, to an `RC_RENDER_SHOT`. `vsync = false` presents
once per game frame (`AutoNoVsync`) and sleeps until the next. `tilt = gyro | mouse | off` limits the tilt
sources.

Later (M6b, if worth it): layers drawn larger than 1× (the characters sampled on the GPU) so that tilt moves
them in sub-pixel steps without blur.

## Colour

Colour comes from **colour packs** in VBoyColor's `.vbcp` format (github.com/yuk27/VBoyColor, GPL-3.0): colours
painted by hand on captures and stored per 8 × 8 character, keyed by a hash of the character's 16 bytes.
The pack holds no game graphics. It is not ours: the manifest pins it, the player fetches it
(`recomp colorpack fetch`, or the browser page by itself), and nothing of it is in this repository or our
downloads (PLAN.md, decision log). The reader (`rc-colorpack`) is written clean-room; what is known of the
format, and how it was measured, is in [RESEARCH.md](RESEARCH.md).

How it applies, in steps:

1. **Tiles** (step 1): when the VIP renders a world or object into the atlas, each pixel's character is
   known; its key is looked up once per character change, and painted pixels take the pack's colour, the
   rest the view's red. Brightness (`BRTA..C`) and fades scale the colour as they scale the red.
2. **More specific colours** (step 2): a character can have other colours at one place of a BG map, in one
   palette, or in one world; the most specific the pack has wins (map cell, then palette, then world,
   then the tile's own), as the public description orders them. The VIP picks the colour set while it
   draws, where it knows the cell's map and place, the palette and the world, and keeps its number in the
   pixel's tag (`Colors::context`); characters without such colours cost one flag test.
   The pack's colours are taken when the VIP draws (`Layers::snapshot`), not when the frame is shown: the
   game streams a sprite's poses into the same characters, which may hold the next pose by then.
3. **The right eye** (step 3): a picture the game draws for the right eye alone (the title's figure, for
   one) uses characters of its own that the pack does not paint. An unpainted texel of a right-only quad
   takes the colour of what the left eye's own pictures show at the same place: the frontmost left-only
   pixel there, or the nearest one up to six pixels beside it, of the same shade (the eyes' pictures
   differ sideways). The colour found is kept for that character and texel until the character changes,
   so later frames only look it up and the colours stay put while the pictures move; a texel that found
   nothing is searched again after 16 frames. About 0.15 ms a frame on the recorded session.
4. **Shared sprite tiles** (step 4, `VBGOCTX1`): a tile several sprites share takes the colours the pack
   has for it as the sprite whose markers (tiles only that sprite has) the frame draws nearest, within 32
   pixels either way; else as step 2.
5. **Unpainted sprite pixels** (step 5): the pack has not every pose of a sprite the game streams, nor every
   pixel of the ones it has. An unpainted texel of an object takes the colour its shade is painted with
   nearest around it in the objects drawn there (its own character, then the rest of the sprite), up to 12
   pixels away; where the sprite has no pixel of that shade painted nearby (a part the pack left out,
   of a shade the rest lacks: squares in a sprite's other colour), the nearest painted pixel's colour
   made as bright as the shade is to its own; else it takes the colours below. On the recorded session's level: from 18–84 red sprite pixels a frame,
   changing with Wario's steps, to 0–6.

Pixels a pack leaves to the mode's own colours (painted magenta, the public description's "auto
colors": the level's blocks, whose outlines alone are painted) take a colour by their shade, a teal
measured on VBoyColor's README picture (`colors::AUTO`), after the context's and the tile's colours.

What the pack does not paint at all (rooms it has no captures of: the second stage, the bonus
games, side rooms; poses it lacks, such as Wario's small ones on the far plane) takes, rather than
the original's red, colours by shade in the spirit of VBoyColor's Auto mode as its README
describes it, with colours of our own (`colors::AUTO_WORLDS`, `colors::AUTO_OBJECTS`): a world by
its depth (`auto_world`: far behind the screen violet, behind it brick, at it amber, before it
sand), an object by its palette (gold, teal, rose, green). Only with a pack: `red` and `gray` stay
the original's.

A tile the pack paints only in contexts (no colours of its own) takes, where none of its contexts
matches, the colours most of its contexts have: the save points' screen is the same at every save point,
but the game puts it into other BG map cells than at the one the pack's captures saw, so its panels were red.
Such a tile that the pack also leaves to the mode's colours (a plain fill: blue gray on the panels) is
used by the stages' far backgrounds too, which the pack does not paint: there its fallback showed as
squares in another colour. Per frame and character (`fills_among_unpainted`), where fewer than one in
nine of the pixels beside it (of other characters) are painted, it takes the colours by depth as the
picture around it (the panels: about one in three painted; a far background: none). A test at the
second stage (`games/vbwarioland/tests/far_background.rs`, with the pack).

Anaglyph shows colour as brightness (the glasses need it); the other views show the colours as they are.

## Wider views

`aspect = 16:9 | 21:9 | window` (`original`: the screen, the default) draws a view wider than the
screen, at the screen's height, with the level going on beside the picture (as WarioLand3Recomp's M6c).
The screen's 384 × 224 picture stays exactly the hardware's: the frame buffers are untouched, only the
layers reach further (`rc_hw::vip::Wide`, set by the host before each frame; `Scene::view` says where the
view lies, the renderer and `compose_view` draw it). The view is at most 640 pixels wide (about 2.9:1).

- **The level's planes go on** (`games/vbwarioland/src/wide.rs`): the BG maps hold only 128 pixels more
  than the screen as a ring the game fills a cell or two ahead, so the planes beside the screen come
  from the level's layout (RESEARCH.md, "Wider views"): the room's list of layers is found (the one
  naming, for each plane, a layer that agrees with what its world shows on screen) and kept while it
  fits, and each plane's columns beside the screen are built as the game builds them. The VIP draws such a world across the whole view: the BG map on the screen, the layer's
  cells beside it (`Plane`), with the same tags, so colour packs, smoothing and the eyes' parallax apply
  there as on the screen. One plane a BG map, with the rows of every world that shows it: the
  stages' far backgrounds show their upper rows plain and their lower rows in an H-bias world of the
  same map, and a plane made for the lower rows alone left the upper ones black beside the screen.
- **At a level's sides** the view stops there and the screen moves off the middle (the level's widest
  plane decides); a level narrower than the view lies in its middle.
- **The title's planes go on** (its hills, mountains and clouds): their BG maps hold the whole plane,
  512 pixels that wrap, which the game scrolls without writing to them, so beside the screen a plane
  is its map as a wider screen would show it. The game module names such maps (`Wide::whole`: in the
  game's title, kept after it only while a map stays as the title left it) and the VIP draws their
  worlds across the view from the map itself as it draws, so the view never shows a map a frame
  older than the screen. The screen stays in the view's middle; the logo and Wario's plane are
  windows on the screen and stay there.
- **Other worlds and objects** that cross the screen's edge are drawn on into the view while a level
  shows; elsewhere (title, menus, save points) they stop at the screen's edge, and the view is black
  beside the picture, as the Virtual Boy's own background (an object across the edge is drawn whole,
  a few pixels beyond it). So it is beside the start's pictures the size of the screen or smaller
  (the forest by the waterfall, the file select, Wario's fall): their maps hold nothing beside the
  screen. The start's cave scenes (the thieves, the treasure room) are built as levels and go on as
  levels do.
- **Objects as far as the view reaches** (`wide::Objects`, a change to the game, as
  WarioLand3Recomp's): the game makes its enemies 80 pixels beyond the screen, ends them 97 behind it
  and draws them only while their place is on the screen (RESEARCH.md, "Wider views"). With a wider
  view these limits are moved out (52 of them, `wide::LIMITS`): making, keeping, turning round and
  waking up by half the view's extra width (rounded up to the game's blocks), so they keep their
  distance to the view's sides; drawing by all of it. Not moved: the writes into the BG map's ring
  (it holds only 512 pixels), Wario's wrap round a screen, and the limits of screens that do not
  scroll (RESEARCH.md). The
  runtime replaces the immediates of those instructions (`Machine::set_patches`), and the
  functions that hold them run on the interpreter (lifted and native code have the original's built
  in): about 240 more instructions interpreted a frame. Where the game compares a sum's sign rather
  than an immediate (whether an object is seen at the screen's left), a register is added to just
  before the instruction instead (`Patch::AddToRegister`). With the original's view nothing is replaced.
  The game plays a little differently (enemies are about longer), so a scripted run goes its own way.
- **The status bar** stays in the view's middle while the screen moves off it: as it draws, the VIP
  takes backgrounds across the screen that have no plane, do not scroll (their source is where they
  are shown) and lie beside the level's rows for such pictures, and moves them to the view's middle.
  Objects stay where they are: in a level the status bar has none, and what reaches into its rows is
  the level's below its ground (Wario stuck in it as a level starts). On the screen the bar's glyphs
  hide such parts where they happen to lie (its ground is transparent); moved to the view's middle
  they would not, so in a wider view of a level the bar's rows show no objects.
- The view a frame shows is the one its pictures were drawn for (the VIP draws a frame ahead of the
  one shown), so the pictures and the view never disagree by a frame.

Held over a scripted session (`games/vbwarioland/tests/wide.rs`), without the objects' change: the
game's frames are the same, the
screen's part of the view is the plain picture in every frame and either eye (the status bar at its place
in the view's middle), beside the screen the level shows in 3060 of 3062 sides and the title's planes
in 812 of 814 (its first frame still shows the screen before it); over the start in full (not
skipped, 5600 frames) no world shows beside the pictures that are the screen's size. Over 24 stages
from every save point, up and down, a plane of the level goes without its layer only for a few frames
as a room starts.

## Pictures every other frame

The game shows some pictures every other frame: the intro's beam of light over the waterfall, a hurt
Wario. At the Virtual Boy's 50 Hz they look half transparent; on a display at 60 Hz or more the frames
repeat unevenly and they flicker. `flicker = blend` (the default; `original`: as they are) draws them half
transparent in every frame (`hw/src/vip/flicker.rs`): a world's picture that was there two frames ago at
the same place while its world showed nothing for those eyes one frame ago, and an object's 8 × 8
picture when its world had objects around it two frames ago and none one frame ago (objects move while
they blink). In the frames without it, its copy from the frame before is shown, at its place among the
quads. About 0.03 ms a frame.

## Outline font

As WarioLand3Recomp's round font (`font`, on by default; menu ROUND FONT; off: the game's own
characters, the original): the game's simple text drawn again from an outline font at the window's
resolution. Which characters make which letter is the game's glyph table
(`games/vbwarioland/assets/glyphs.txt`): a letter's cells left to right and row by row, each by the key
of its 16 bytes (`rc_colorpack::tile_key`, as colour packs key them) and its flip. Virtual Boy Wario
Land's simple text is its digits: the status bar's (8 × 16, on a filled background, a shadow to their
right; characters 1984–1993 above 2000–2009 while a level runs) and a save point's totals of coins and
time (8 × 16 with an outline), and the clocks' colons. The times sign stays the game's (the font has
none); the headings (TOTAL COINS, the map's numbers) are letters across cell borders or drawn into
boxes and stay too **(open: a table of their pieces, as WarioLand3Recomp's map names)**.

- **Finding them** (`hw/src/vip.rs`, `find_text`): for each normal world the VIP draws (not H-bias,
  affine or a wider view's plane), the cells under its quad whose key the table has; a letter where all
  its cells are there in order and whole in the quad. About 1 400 cells a world, keys looked up per
  character once a frame.
- **Its colours** (`glyph`): from the frame's own colours (the pack's, else the original's): the cell
  box's most used shade (or transparency) is the background, the brightest other shade the ink, shade 2
  below shade 3 its shadow, shade 1 around it its outline, each the colour most of its pixels have; the
  ink's box (the shadow's column left out) is where the glyph goes. The scene gives each as a
  `rc_hw::text::Glyph` beside the quads; its atlas stays the game's, so `compose` and screenshots are
  the original.
- **Drawing them** (`render/src/glyphs.rs`): the renderer fills the letter's cells in its copy of the
  atlas with the background and draws the glyph right after the quad it lies in (its parallax, eyes and
  tilt). Each glyph is rasterized once per character and box size (ab_glyph) into a coverage texture at
  the factor the picture is shown at (screen pixels rounded up, at most 16), fitted as WarioLand3Recomp
  does: the box's height, its width within a third of the font's proportions, centred. The shader takes
  ink, shadow (one pixel to the right) and outline (the coverage one pixel around, eight samples) from
  the same coverage. The font is M PLUS Rounded 1c Bold as WarioLand3Recomp cut it down
  (`assets/fonts/`, SIL Open Font License, `LICENSES/MPLUSRounded1c.txt`).
- A test (`games/vbwarioland/tests/font.rs`) sets a file's totals to 12 345 coins and 9:47:58 and finds,
  at its save point, exactly those digits and the status bar's in both eyes; the frame hashes do not
  change with it.

## Smooth motion

As WarioLand3Recomp's SMOOTH SCROLL (`interpolate`, on by default; menu SMOOTH MOTION;
off: each frame as it is, the original): the motion between the game's frames is drawn at every
refresh of the display, a frame behind. The game draws 50 frames a second; a 60 Hz display showed
every fifth frame twice (a jerk five times a second), and faster displays more often. The game's
frames, their hashes and screenshots stay as they are.

- **What moved** (`hw/src/vip.rs`, `track_motion`): the VIP finds each quad in the frame drawn before.
  A world (by world and eye, the same BG map, mode and size) keeps its window on the screen and
  scrolls its content inside it: `Quad::motion` is where the window was, `Quad::scroll` how far the
  content moved within it. For that the VIP draws a margin of 8 pixels (`PAD`) of the world's
  picture around its window (`Quad::pad`, texels outside the quad in the atlas; the frame buffers
  stay the window's). An object is found by its character: at its index, else the nearest object of
  the frame before with it (the title's Nintendo logo changes indices with other objects every
  frame; matched by index alone it shook by 16 pixels). Objects that touch (within a pixel, the
  same parallax) move as one, by the step more than half of their parts made; else none (Wario's
  club on the title changes its pose, its characters found here and there: it shook). A step back to
  where it was two frames ago is drawn as it is (bobbing in place: drawn between at a display's
  other rate it would beat). Steps farther than the margin (a world) or 16 pixels (an object) are
  jumps and drawn as they are, as anything new.
- **Drawing between** (`layers.wgsl`, `Renderer::behind`): each quad is drawn back along its motion
  and its texels back along its scrolling, by `behind` (1: the frame before's places, 0: this
  frame's). The window sets it at each refresh from the time since the frame began (`1 −` the
  part of 20 ms gone); the page from its frame clock. Fast forward and the menu show the frame as
  it is. A letter from the outline font moves with its content.
- Tests: the renderer at `behind = 1` equals a quad placed where it was (`render/src/tests.rs`); over
  the walk into the first level each frame moved a frame back differs from the frame before in
  about a fifth of the pixels the frames differ in (the rest is what really changes: Wario's
  poses, an animated picture), the frame hashes the same; on the title and the file select no object
  moves farther than a pixel, the bats' bob (`games/vbwarioland/tests/motion.rs`).

## The Nintendo Switch

wgpu has no backend for the Switch (its GLES backend is built for Windows, Linux, Android and FreeBSD
only, and loads EGL dynamically, which homebrew cannot). There `rc_platform::screen` draws the same scene
with SDL's renderer, on the GPU (OpenGL ES 2 through Mesa): the atlas as a texture (only its rows that
changed uploaded, as wide as the quads reach), each quad copied to its place (`SDL_RenderTexture`) with
its parallax (its edges rounded to whole output pixels, so that quads side by side meet without a
seam at a scale that is no whole number), clipped to the picture, smooth motion included (the quad moved and its source rectangle
scrolled by `behind`, in fractions of a pixel); the 3d view tilts as the GPU's does; anaglyph draws each
eye into a texture of its own and adds the left one's red to the right one's green and blue. Scaled
without filtering by default on the Switch (`smooth = false` there; on, bilinear, not OmniScale); black and
white converts the atlas as it is uploaded. Not there: the outline font (`font = false` there), Cardboard's
lens correction (side by side without it), `RC_WINDOW_SHOT`. Smooth motion is off by default there
(`interpolate = false`: its margins cost the Switch's cores). With `show_fps` the program writes every
250 frames where the time went: `frames:` the game (its drawing), the colours, the window; `screen:` the
atlas's upload, the drawing calls, presenting.

## Only the eyes the view shows

A view of one eye (`2d`, `right`) shows one eye's layers; the VIP draws only those (`Vip::eyes_shown`,
set by the window and the page from the view): for every world in depth (about two in five in a level)
the other eye's picture is neither drawn, coloured nor uploaded, nor its frame buffer written. The
recorded session's level: drawing 1.6 → 1.0 ms a frame, colours 1.0 → 0.65 ms; the left eye's
picture pixel for pixel the same. The 3d view keeps both (the depth of the pictures the game draws per
eye comes from the right eye's); headless runs draw both, as the hardware (the frame hashes' reference;
`RC_EYES=left` measures one). On the Switch the window's vsync is adaptive: a picture late for the
display shows at once rather than at the next refresh.

## The colours' cost

The colours of a frame's quads are worked out texel by texel (`Vip::scene`): a painted texel at full
brightness is its code's bytes, a fill's fallback set is looked up once a frame per character, and colour
step 5 (an object's unpainted texels from the sprite around it) keeps its answers from frame to frame
by what its search saw (the painted pixels around the object, the texels asked for, the shades' peaks;
compared whole, so an answer is only reused for the very same question). The recorded session's level,
one eye: 0.54 → 0.32 ms a frame, every picture of the session pixel for pixel the same. The Switch's
window uploads only what changed since its last upload, in blocks of 128 columns (a sprite's new pose:
its few texels, not the atlas's width).

## On several cores

The layers' pictures, their colours and the pack's colours of their texels (the snapshot) are work
that the frames' other parts do not wait on in between: `rc_hw::parallel` spreads it over a pool of
threads started once (rayon's; three at most, `threads` in the settings, `RC_THREADS`), and puts the
results together in order, so the picture is the same with any number of threads (the recorded
session's pictures with one and with three, compared). The worlds are rendered each on a thread and
placed in their order (the frame buffers are drawn back to front); the snapshot and the colours go
by pieces of 16 atlas rows of a shelf, the texels left to colour steps 3 to 5 sorted back into the
quads' order. On the Switch the pool's threads are pinned to cores 0 to 2 (`svcSetThreadCoreMask`:
libnx starts every thread on the program's core). The browser's page has one thread: there it all
runs in order.
