# Rendering: layers, depth and colour

The Virtual Boy shows each eye a 384 × 224 picture in four shades of red. Its 3D effect is nothing but
horizontal offsets: the VIP draws a frame as up to 32 **worlds** (back to front, world 31 first), each placed
at `x − p` for the left eye and `x + p` for the right, `p` being the world's parallax; objects carry a
parallax each. This project keeps that structure all the way to the screen.

## The VIP's output: a scene of layers

`rc_hw::scene::Scene`, made by the VIP each frame:

| Field | Meaning |
|-------|---------|
| `atlas` | 2048 × 2048 RGBA: the frame's layer pictures, packed; shared between frames when nothing changed |
| `quads` | back to front: a rectangle of the atlas, where it goes on screen with no parallax, its `parallax`, which eyes show it, the world it comes from |
| `background` | what shows where no layer does (the VIP's background colour) |

What becomes a quad:

- **A normal world**: its window, one quad with the world's parallax (`GP`). The source parallax (`MP`) is
  already in the picture, as the hardware samples the background map.
- **H-bias and affine worlds**: lines are shifted (H-bias) or sampled (affine) differently per eye, so one
  quad per eye, each with parallax 0 and the eye's own picture.
- **Object worlds**: one quad per object, each with its own parallax (`JP`), so objects at different depths
  in one world are separate layers.
- **A frame the CPU drew itself** into the frame buffers (or anything the VIP model cannot split): the frame
  buffers as one quad per eye.
- **Per-eye pictures** (a left-only world next to a right-only partner): one quad per eye, as drawn; for
  the layers view their depth comes from their disparity **(open, M6b)**.

`scene::compose(scene, eye)` is the reference: the picture of one eye as the hardware composes it. It must
equal the VIP's frame buffer (M6b test) and the renderer must equal it at 1× (`rc-render`'s test, on a real
adapter, passing since M0).

## The renderer (`rc-render`, wgpu)

One render pipeline, one instanced quad per layer rectangle; the fragment shader reads the atlas texel for
texel (`textureLoad`, no filtering) and discards alpha 0. Per pass a uniform holds the shift a parallax unit
causes and the eye mask. Views:

| View | Passes |
|------|--------|
| `left`, `right` | one eye, shift ∓1 per parallax unit: exactly the hardware's picture |
| `anaglyph` | left eye into red, right eye into green and blue (pipelines with write masks), each as its brightness |
| `side-by-side`, `cross-eyed` | both eyes, each in its own viewport (for VR viewers and free viewing) |
| `layers` (default) | one picture from the middle: each quad moved by `parallax × depth × tilt` on both axes |

The **layers view** is the new way to see the game's depth on a flat screen: with tilt from a phone's gyro,
a gamepad's gyro or the mouse (right button held), far layers and near objects move apart as if looking past
them, as with parallax wallpapers. Tilt is the gyro's integral pulled back to the centre (`rc_platform::tilt`),
so the picture settles when the device is held still and drift never adds up.

**Pacing**: the game runs at the VIP's ~50 Hz; the window presents at the display's rate (FIFO). A game frame
is presented as many times as the display refreshes during its 20 ms, each time with the current tilt.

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
2. **More specific colours** (step 2): VBoyColor looks a tile's colours up by map cell, then palette, then
   layer, then the tile, and gives shared sprite tiles a character's colours when that character's own
   tiles are drawn nearby. These live in the sections after the tile records **(open)**.
3. **The right eye** (step 3): pictures only the right eye shows take their left partner's colours.

Anaglyph shows colour as brightness (the glasses need it); the other views show the colours as they are.
