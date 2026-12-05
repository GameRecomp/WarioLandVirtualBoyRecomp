// SPDX-License-Identifier: MIT
//! The SDL3 window: SDL for input and output (events, keyboard, gamepads, the device's gyro and
//! the gamepads' ones, the mouse), wgpu for the picture on a surface made from SDL's window
//! (`handles`), drawn by `rc-render`.
//!
//! Pacing: the surface presents in step with the display (vsync, no tearing), and a game frame
//! lasts until its 20 ms are up. So on a 60 Hz display a game frame is presented once or twice,
//! each time with the tilt as it is then: the layers follow the gyro at the display's rate, the
//! game keeps the Virtual Boy's.

use crate::handles::{self, Handles};
use crate::menu::{Effect, Menu, Outcome, Press};
use crate::settings::Settings;
use crate::tilt::Tilt;
use crate::touch::Touch;
use crate::{
    keypad, Button, Host, Input, Options, Scene, TiltSource, View, AUDIO_RATE, FRAME_NANOS,
};
use rc_hw::scene::{ViewRect, EYE_H, EYE_W};
use rc_render::{Camera, Renderer, Target};
use sdl3_sys::everything::*;
use std::ffi::{CStr, CString};
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub struct Window {
    window: *mut SDL_Window,
    handles: Handles,
    /// Kept to make the surface again (Android takes it away in the background).
    instance: wgpu::Instance,
    /// Dropped before the window (Drop).
    surface: Option<wgpu::Surface<'static>>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    gamepads: Vec<(SDL_JoystickID, *mut SDL_Gamepad)>,
    sensors: Vec<*mut SDL_Sensor>,
    /// Null when no audio device could be opened: the game runs silently then.
    audio: *mut SDL_AudioStream,
    /// 0 to 1.
    volume: f32,
    /// The last gyro sample's time (ns, the sensor's clock).
    gyro_at: Option<u64>,
    tilt: Tilt,
    /// The on-screen buttons (shown with the first touch, unless the settings turn them off).
    touch: Option<Touch>,
    view: View,
    /// The view's shape (`aspect`).
    aspect: crate::Aspect,
    /// The game's simple text from the outline font (`font`).
    font: bool,
    /// Motion drawn between the game's frames (`interpolate`).
    interpolate: bool,
    depth: f32,
    /// The keyboard (from the settings).
    keys: Vec<(SDL_Scancode, Button)>,
    tilt_source: TiltSource,
    vsync: bool,
    fullscreen: bool,
    quit: bool,
    /// Game frames shown so far.
    frames: u64,
    /// `RC_WINDOW_SHOT=file.png@N`: what the window shows at frame N (checking the renderer), drawn
    /// again at the window's size into a texture by a renderer of its own.
    shot: Option<(u64, String)>,
    shot_renderer: Option<Renderer>,
    /// When the current game frame is due to end.
    next: Instant,
    /// The settings as read (the menu changes and saves them), whether the menu and fast
    /// forward are allowed.
    settings: Settings,
    menu_enabled: bool,
    fast_forward: bool,
    /// The settings `rumble` and `rewind`.
    rumble: bool,
    rewind: bool,
    /// Fast forward held at the last frame (no rumble then).
    fast: bool,
    /// The device's own vibrator (a phone's, through SDL's haptics), opened at the first rumble
    /// without a gamepad on a touch screen; null when there is none.
    vibrator: *mut SDL_Haptic,
    vibrator_tried: bool,
    /// The settings menu while it is open; the game waits.
    menu: Option<Menu>,
    /// `RC_MENU=N`: the menu opens at frame N (checking it with `RC_WINDOW_SHOT`).
    menu_at: Option<u64>,
    /// `show_fps`: the game's frames since `fps_since`, the last rate measured.
    show_fps: bool,
    /// The developer menu's change, for the next frame's input.
    edit: Option<crate::DevEdit>,
    teleports: Vec<(u32, String)>,
    fps_frames: u32,
    fps_since: Instant,
    fps: f32,
}

fn error(what: &str) -> String {
    // SAFETY: SDL_GetError returns a valid, NUL-terminated string owned by SDL.
    let msg = unsafe { CStr::from_ptr(SDL_GetError()) };
    format!("{what}: {}", msg.to_string_lossy())
}

/// Gamepad buttons by position: A right, B below, as the Virtual Boy's controller has them.
const BUTTONS: [(SDL_GamepadButton, u16); 10] = [
    (SDL_GAMEPAD_BUTTON_DPAD_UP, keypad::LEFT_UP),
    (SDL_GAMEPAD_BUTTON_DPAD_DOWN, keypad::LEFT_DOWN),
    (SDL_GAMEPAD_BUTTON_DPAD_LEFT, keypad::LEFT_LEFT),
    (SDL_GAMEPAD_BUTTON_DPAD_RIGHT, keypad::LEFT_RIGHT),
    (SDL_GAMEPAD_BUTTON_EAST, keypad::A),
    (SDL_GAMEPAD_BUTTON_SOUTH, keypad::B),
    (SDL_GAMEPAD_BUTTON_LEFT_SHOULDER, keypad::L),
    (SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER, keypad::R),
    (SDL_GAMEPAD_BUTTON_START, keypad::START),
    (SDL_GAMEPAD_BUTTON_BACK, keypad::SELECT),
];

impl Window {
    pub fn open(options: &Options) -> Result<Window, String> {
        let title = CString::new(options.title.as_str()).map_err(|e| e.to_string())?;
        let scale = options.scale.max(1) as i32;
        // SAFETY: plain SDL calls in the documented order; every pointer is checked before use
        // and owned by the returned Window, which releases them in Drop.
        let (window, handles) = unsafe {
            // Android's back button as a key (AC_BACK: the menu), not the end of the app.
            if cfg!(target_os = "android") {
                SDL_SetHint(SDL_HINT_ANDROID_TRAP_BACK_BUTTON, c"1".as_ptr());
            }
            if !SDL_Init(SDL_INIT_VIDEO | SDL_INIT_GAMEPAD | SDL_INIT_SENSOR) {
                return Err(error("SDL_Init"));
            }
            let mut flags =
                SDL_WINDOW_RESIZABLE | SDL_WINDOW_HIGH_PIXEL_DENSITY | handles::WINDOW_FLAGS;
            // Android: always the whole screen (SDL hides the system bars, sticky immersive, only
            // for a fullscreen window).
            if options.fullscreen || cfg!(target_os = "android") {
                flags |= SDL_WINDOW_FULLSCREEN;
            }
            let window = SDL_CreateWindow(
                title.as_ptr(),
                window_width(options.aspect) * scale,
                EYE_H as i32 * scale,
                flags,
            );
            if window.is_null() {
                return Err(error("SDL_CreateWindow"));
            }
            set_icon(window);
            (window, handles::get(window)?)
        };

        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        // SAFETY: the handles name SDL's window (and its Metal view), which outlive the surface:
        // Drop drops the surface first.
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: Some(handles.display),
                raw_window_handle: handles.window,
            })
        }
        .map_err(|e| format!("wgpu surface: {e}"))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .map_err(|e| format!("no graphics adapter: {e}"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("vb"),
            required_limits:
                wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| format!("wgpu device: {e}"))?;
        let caps = surface.get_capabilities(&adapter);
        // A plain (not sRGB) format: the game's colours reach the display as they are.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or(caps.formats.first().copied())
            .ok_or("the surface offers no format")?;
        let (w, h) = pixel_size(window);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: wgpu::SurfaceColorSpace::Auto,
            width: w,
            height: h,
            present_mode: if options.vsync {
                wgpu::PresentMode::Fifo
            } else {
                wgpu::PresentMode::AutoNoVsync
            },
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };
        surface.configure(&device, &config);
        let mut renderer = Renderer::new(&device, format);
        renderer.integer_scale = options.integer_scale;
        renderer.smooth = options.smooth;
        renderer.gray = options.palette == crate::Palette::Gray;
        eprintln!(
            "graphics: {} ({:?})",
            adapter.get_info().name,
            adapter.get_info().backend
        );

        let mut w = Window {
            window,
            handles,
            instance,
            surface: Some(surface),
            config,
            device,
            queue,
            renderer,
            gamepads: Vec::new(),
            sensors: Vec::new(),
            audio: open_audio(),
            volume: options.volume.min(100) as f32 / 100.0,
            gyro_at: None,
            tilt: Tilt::default(),
            touch: options.touch.then(Touch::default),
            view: options.view,
            aspect: options.aspect,
            font: options.font,
            interpolate: options.interpolate,
            depth: options.depth,
            keys: scancodes(&options.keys),
            tilt_source: options.tilt,
            vsync: options.vsync,
            fullscreen: options.fullscreen || cfg!(target_os = "android"),
            quit: false,
            frames: 0,
            shot: std::env::var("RC_WINDOW_SHOT").ok().and_then(|v| {
                let (path, n) = v.rsplit_once('@')?;
                Some((n.parse().ok()?, path.to_string()))
            }),
            shot_renderer: None,
            settings: options.settings.clone().unwrap_or_default(),
            menu_enabled: options.menu,
            fast_forward: options.fast_forward,
            rumble: options.rumble,
            rewind: options.rewind,
            fast: false,
            vibrator: std::ptr::null_mut(),
            vibrator_tried: false,
            menu: None,
            menu_at: std::env::var("RC_MENU").ok().and_then(|n| n.parse().ok()),
            next: Instant::now(),
            show_fps: options.show_fps,
            edit: None,
            teleports: options.teleports.clone(),
            fps_frames: 0,
            fps_since: Instant::now(),
            fps: 0.0,
        };
        w.open_sensors();
        Ok(w)
    }

    /// The device's own gyros (phones, tablets).
    fn open_sensors(&mut self) {
        // SAFETY: SDL returns an array of `count` ids (freed here) or null.
        unsafe {
            let mut count = 0;
            let ids = SDL_GetSensors(&mut count);
            if ids.is_null() {
                return;
            }
            for &id in std::slice::from_raw_parts(ids, count.max(0) as usize) {
                if SDL_GetSensorTypeForID(id) == SDL_SENSOR_GYRO {
                    let s = SDL_OpenSensor(id);
                    if !s.is_null() {
                        self.sensors.push(s);
                    }
                }
            }
            SDL_free(ids.cast());
        }
    }

    /// A gyro sample (rad/s about x, y, z) at `at` ns; `device`: the phone itself, held
    /// in landscape, else a gamepad held flat.
    fn gyro(&mut self, data: [f32; 3], at: u64, device: bool) {
        if !self.tilt_source.gyro() {
            return;
        }
        let dt = self
            .gyro_at
            .map_or(0.0, |t| at.saturating_sub(t) as f32 * 1e-9);
        self.gyro_at = Some(at);
        let speed = if device {
            // Landscape: turning about the device's x axis is left and right **(open: the signs
            // per orientation, checked on devices)**.
            // SAFETY: the window is alive.
            let o =
                unsafe { SDL_GetCurrentDisplayOrientation(SDL_GetDisplayForWindow(self.window)) };
            let s = if o == SDL_ORIENTATION_LANDSCAPE_FLIPPED {
                -1.0
            } else {
                1.0
            };
            [s * data[0], -s * data[1]]
        } else {
            [-data[1], -data[0]]
        };
        self.tilt.turn(speed, dt);
    }

    fn events(&mut self) {
        // SAFETY: SDL_Event is a plain C union; SDL_PollEvent fills it, and only the member that
        // its type names is read.
        unsafe {
            let mut ev: SDL_Event = std::mem::zeroed();
            while SDL_PollEvent(&mut ev) {
                let ty = SDL_EventType(ev.r#type);
                if ty == SDL_EVENT_QUIT {
                    self.quit = true;
                } else if ty == SDL_EVENT_KEY_DOWN && self.menu.is_some() {
                    let sc = ev.key.scancode;
                    let press = match sc {
                        s if s == SDL_SCANCODE_UP => Some(Press::Up),
                        s if s == SDL_SCANCODE_DOWN => Some(Press::Down),
                        s if s == SDL_SCANCODE_LEFT => Some(Press::Left),
                        s if s == SDL_SCANCODE_RIGHT => Some(Press::Right),
                        s if s == SDL_SCANCODE_RETURN || s == SDL_SCANCODE_SPACE => {
                            Some(Press::Confirm)
                        }
                        s if s == SDL_SCANCODE_ESCAPE
                            || s == SDL_SCANCODE_BACKSPACE
                            || s == SDL_SCANCODE_F1
                            || s == SDL_SCANCODE_AC_BACK =>
                        {
                            Some(Press::Back)
                        }
                        _ => None,
                    };
                    if let Some(p) = press {
                        self.menu_press(p);
                    }
                } else if ty == SDL_EVENT_KEY_DOWN && !ev.key.repeat {
                    let alt = (ev.key.r#mod & SDL_KMOD_ALT) != 0;
                    let sc = ev.key.scancode;
                    // Android's back button opens the menu too.
                    let menu_key = sc == SDL_SCANCODE_F1
                        || (cfg!(target_os = "android") && sc == SDL_SCANCODE_AC_BACK);
                    if menu_key && self.menu_enabled {
                        self.menu = Some(self.new_menu());
                    } else if cfg!(target_os = "android") {
                        // Always the whole screen there.
                    } else if sc == SDL_SCANCODE_F11 || (alt && sc == SDL_SCANCODE_RETURN) {
                        self.fullscreen = !self.fullscreen;
                        SDL_SetWindowFullscreen(self.window, self.fullscreen);
                    } else if sc == SDL_SCANCODE_ESCAPE && self.fullscreen {
                        self.fullscreen = false;
                        SDL_SetWindowFullscreen(self.window, false);
                    } else if sc == SDL_SCANCODE_V {
                        self.view = self.view.next();
                        eprintln!("view: {}", self.view.name());
                    }
                } else if ty == SDL_EVENT_GAMEPAD_BUTTON_DOWN {
                    let b = SDL_GamepadButton(i32::from(ev.gbutton.button));
                    if self.menu.is_some() {
                        let press = match b {
                            x if x == SDL_GAMEPAD_BUTTON_DPAD_UP => Some(Press::Up),
                            x if x == SDL_GAMEPAD_BUTTON_DPAD_DOWN => Some(Press::Down),
                            x if x == SDL_GAMEPAD_BUTTON_DPAD_LEFT => Some(Press::Left),
                            x if x == SDL_GAMEPAD_BUTTON_DPAD_RIGHT => Some(Press::Right),
                            x if x == SDL_GAMEPAD_BUTTON_EAST || x == SDL_GAMEPAD_BUTTON_START => {
                                Some(Press::Confirm)
                            }
                            x if x == SDL_GAMEPAD_BUTTON_SOUTH || x == SDL_GAMEPAD_BUTTON_BACK => {
                                Some(Press::Back)
                            }
                            _ => None,
                        };
                        if let Some(p) = press {
                            self.menu_press(p);
                        }
                    } else if self.menu_enabled
                        && (b == SDL_GAMEPAD_BUTTON_START || b == SDL_GAMEPAD_BUTTON_BACK)
                    {
                        // Back and Start together open the menu.
                        let pad = SDL_GetGamepadFromID(ev.gbutton.which);
                        if !pad.is_null()
                            && SDL_GetGamepadButton(pad, SDL_GAMEPAD_BUTTON_START)
                            && SDL_GetGamepadButton(pad, SDL_GAMEPAD_BUTTON_BACK)
                        {
                            self.menu = Some(self.new_menu());
                        }
                    }
                } else if ty == SDL_EVENT_GAMEPAD_ADDED {
                    let id = ev.gdevice.which;
                    let pad = SDL_OpenGamepad(id);
                    if !pad.is_null() {
                        if SDL_GamepadHasSensor(pad, SDL_SENSOR_GYRO) {
                            SDL_SetGamepadSensorEnabled(pad, SDL_SENSOR_GYRO, true);
                        }
                        self.gamepads.push((id, pad));
                    }
                } else if ty == SDL_EVENT_GAMEPAD_REMOVED {
                    let id = ev.gdevice.which;
                    self.gamepads.retain(|&(i, p)| {
                        if i == id {
                            SDL_CloseGamepad(p);
                        }
                        i != id
                    });
                } else if ty == SDL_EVENT_SENSOR_UPDATE {
                    let s = ev.sensor;
                    self.gyro([s.data[0], s.data[1], s.data[2]], s.sensor_timestamp, true);
                } else if ty == SDL_EVENT_GAMEPAD_SENSOR_UPDATE
                    && ev.gsensor.sensor == SDL_SENSOR_GYRO.0
                {
                    let s = ev.gsensor;
                    self.gyro(s.data, s.sensor_timestamp, false);
                } else if ty == SDL_EVENT_FINGER_DOWN || ty == SDL_EVENT_FINGER_MOTION {
                    if let Some(t) = &mut self.touch {
                        t.put(ev.tfinger.fingerID.0, [ev.tfinger.x, ev.tfinger.y]);
                    }
                } else if ty == SDL_EVENT_FINGER_UP || ty == SDL_EVENT_FINGER_CANCELED {
                    if let Some(t) = &mut self.touch {
                        t.lift(ev.tfinger.fingerID.0);
                    }
                } else if ty == SDL_EVENT_DID_ENTER_BACKGROUND {
                    // Android destroys the native window behind the surface: let go of it.
                    if cfg!(target_os = "android") {
                        self.surface = None;
                    }
                } else if ty == SDL_EVENT_DID_ENTER_FOREGROUND {
                    if self.surface.is_none() {
                        self.remake_surface();
                    }
                } else if ty == SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED {
                    self.reconfigure();
                }
            }
        }
        self.touch_menu();
    }

    /// The on-screen buttons and the menu: its button or Start and Select together open and
    /// close it, and while it is open the pad works it (A confirms, B goes back).
    fn touch_menu(&mut self) {
        let (w, h) = (self.config.width as f32, self.config.height as f32);
        let open = self.menu.is_some();
        let Some(t) = &mut self.touch else {
            return;
        };
        let (toggle, presses) = t.menu(w, h, open);
        if toggle && open {
            self.menu_press(Press::Back);
        } else if toggle && self.menu_enabled {
            self.menu = Some(self.new_menu());
        }
        for p in presses {
            self.menu_press(p);
        }
    }

    /// The buttons held now, from the keyboard and every gamepad; the mouse's tilt.
    fn input(&mut self) -> Input {
        // The view's shape: the setting's, or the window's (each picture's, side by side).
        let columns = if matches!(self.view, View::SideBySide | View::CrossEyed) {
            2
        } else {
            1
        };
        let mut input = Input {
            quit: self.quit,
            aspect: self
                .aspect
                .ratio(Some((self.config.width / columns, self.config.height))),
            font: self.font,
            interpolate: self.interpolate,
            ..Input::default()
        };
        // SAFETY: SDL's keyboard state array has an entry for every scancode and lives as long
        // as SDL; the gamepads in the list are open.
        unsafe {
            let mut n = 0;
            let state = SDL_GetKeyboardState(&mut n);
            let held = |sc: SDL_Scancode| sc.0 < n && *state.add(sc.0 as usize);
            for &(sc, button) in &self.keys {
                if held(sc) {
                    match button {
                        Button::Pad(bits) => input.keys |= bits,
                        Button::FastForward => input.fast_forward = true,
                        Button::Rewind => input.rewind = true,
                    }
                }
            }
            for &(_, pad) in &self.gamepads {
                for (b, bit) in BUTTONS {
                    if SDL_GetGamepadButton(pad, b) {
                        input.keys |= bit;
                    }
                }
                let axis = |a| f32::from(SDL_GetGamepadAxis(pad, a)) / 32767.0;
                let stick = |x: f32, y: f32, bits: [u16; 4]| {
                    let mut k = 0;
                    if y < -0.5 {
                        k |= bits[0];
                    }
                    if y > 0.5 {
                        k |= bits[1];
                    }
                    if x < -0.5 {
                        k |= bits[2];
                    }
                    if x > 0.5 {
                        k |= bits[3];
                    }
                    k
                };
                input.keys |= stick(
                    axis(SDL_GAMEPAD_AXIS_LEFTX),
                    axis(SDL_GAMEPAD_AXIS_LEFTY),
                    [
                        keypad::LEFT_UP,
                        keypad::LEFT_DOWN,
                        keypad::LEFT_LEFT,
                        keypad::LEFT_RIGHT,
                    ],
                );
                input.keys |= stick(
                    axis(SDL_GAMEPAD_AXIS_RIGHTX),
                    axis(SDL_GAMEPAD_AXIS_RIGHTY),
                    [
                        keypad::RIGHT_UP,
                        keypad::RIGHT_DOWN,
                        keypad::RIGHT_LEFT,
                        keypad::RIGHT_RIGHT,
                    ],
                );
                input.fast_forward |= axis(SDL_GAMEPAD_AXIS_RIGHT_TRIGGER) > 0.5;
                input.rewind |= axis(SDL_GAMEPAD_AXIS_LEFT_TRIGGER) > 0.5;
            }
            // The right mouse button held: the pointer tilts the layers.
            let (mut x, mut y) = (0.0f32, 0.0f32);
            let buttons = SDL_GetMouseState(&mut x, &mut y);
            let (mut w, mut h) = (0, 0);
            SDL_GetWindowSize(self.window, &mut w, &mut h);
            self.tilt.point(
                (self.tilt_source.mouse() && buttons & SDL_BUTTON_RMASK != 0 && w > 0 && h > 0)
                    .then(|| [x / w as f32 * 2.0 - 1.0, y / h as f32 * 2.0 - 1.0]),
            );
        }
        if let Some(t) = &self.touch {
            let (w, h) = (self.config.width as f32, self.config.height as f32);
            input.keys |= t.keys(w, h);
            input.rewind |= t.rewind(w, h);
        }
        if !self.fast_forward {
            input.fast_forward = false;
        }
        input.rewind &= self.rewind;
        self.fast = input.fast_forward;
        input.edit = self.edit.take();
        input.keys |= keypad::SIGNATURE;
        input
    }

    /// A new surface for the window as it is now (its native handles may be new), configured as
    /// before; none when that fails (tried again at the next return to the foreground).
    fn remake_surface(&mut self) {
        let made = handles::get(self.window).and_then(|h| {
            // SAFETY: as in `open`: the handles name SDL's window, which outlives the surface.
            let s = unsafe {
                self.instance
                    .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                        raw_display_handle: Some(h.display),
                        raw_window_handle: h.window,
                    })
            }
            .map_err(|e| e.to_string())?;
            Ok((h, s))
        });
        match made {
            Ok((h, s)) => {
                // The Metal view (Apple) stays the one made at the start.
                self.handles.display = h.display;
                self.handles.window = h.window;
                let (w, hgt) = pixel_size(self.window);
                self.config.width = w;
                self.config.height = hgt;
                s.configure(&self.device, &self.config);
                self.surface = Some(s);
            }
            Err(e) => eprintln!("the surface could not be made again: {e}"),
        }
    }

    /// A press in the menu: changes take effect as far as they can now.
    fn menu_press(&mut self, p: Press) {
        let Some(m) = self.menu.as_mut() else {
            return;
        };
        match m.press(p) {
            Outcome::Stay => {}
            Outcome::Changed(e) => {
                let s = m.settings.clone();
                self.take_settings(&s, e);
            }
            Outcome::Close { save } => {
                if save {
                    let s = m.settings.clone();
                    self.settings = s.clone();
                    match s.save(&crate::user_dir()) {
                        Ok(()) => eprintln!("settings saved"),
                        Err(e) => eprintln!("settings: {e}"),
                    }
                } else {
                    // Closed without saving: back to the settings as they were.
                    let s = self.settings.clone();
                    self.take_settings(&s, Effect::Window);
                }
                self.menu = None;
            }
            // The game module makes it with the next frame's input; the menu stays, but for a
            // teleport, which starts the game again elsewhere.
            Outcome::Edit(e) => {
                self.edit = Some(e);
                if matches!(e, crate::DevEdit::Teleport(_)) {
                    self.menu = None;
                }
            }
        }
    }

    /// Takes over settings: what the window shows and reads at once, the window's size and full
    /// screen when `e` asks for it. The colour pack waits for the next start.
    fn take_settings(&mut self, s: &Settings, e: Effect) {
        self.view = s.view;
        self.aspect = s.aspect;
        self.font = s.font;
        self.interpolate = s.interpolate;
        self.depth = s.depth;
        self.tilt_source = s.tilt;
        self.volume = s.volume.min(100) as f32 / 100.0;
        self.fast_forward = s.fast_forward;
        self.rumble = s.rumble;
        self.rewind = s.rewind;
        self.show_fps = s.show_fps;
        self.renderer.integer_scale = s.integer_scale;
        self.renderer.smooth = s.smooth;
        self.renderer.gray = s.palette == crate::Palette::Gray;
        match (&self.touch, s.touch) {
            (None, true) => self.touch = Some(Touch::default()),
            (Some(_), false) => self.touch = None,
            _ => {}
        }
        if self.vsync != s.vsync {
            self.vsync = s.vsync;
            self.config.present_mode = if s.vsync {
                wgpu::PresentMode::Fifo
            } else {
                wgpu::PresentMode::AutoNoVsync
            };
            if let Some(surface) = &self.surface {
                surface.configure(&self.device, &self.config);
            }
        }
        if e == Effect::Window {
            // SAFETY: the window is alive.
            unsafe {
                let full = s.fullscreen || cfg!(target_os = "android");
                if self.fullscreen != full {
                    self.fullscreen = full;
                    SDL_SetWindowFullscreen(self.window, full);
                }
                if !self.fullscreen {
                    let k = s.scale.max(1) as i32;
                    SDL_SetWindowSize(self.window, window_width(s.aspect) * k, EYE_H as i32 * k);
                }
            }
        }
    }

    /// The settings menu as it opens: the settings as read, the game's places to go.
    fn new_menu(&self) -> Menu {
        let mut m = Menu::new(self.settings.clone());
        m.targets = self.teleports.clone();
        m
    }

    /// The picture over the game, at its place and scale: the menu while it is open, else the
    /// frames a second when `show_fps` asks for them (in the menu's letters, top left).
    fn overlay(&self) -> Option<Vec<u32>> {
        if let Some(m) = &self.menu {
            return Some(m.draw());
        }
        self.show_fps.then(|| {
            let mut px = vec![0u32; crate::menu::W * crate::menu::H];
            let text = format!("{:.0} FPS {:.0} HZ", self.fps, self.refresh_rate());
            crate::menu::text(&mut px, 2, 2, &text, 0xff40_f0ff);
            px
        })
    }

    /// The display's refresh rate as SDL reports it (0 when it does not know).
    fn refresh_rate(&self) -> f32 {
        // SAFETY: the window is alive; SDL returns a mode it owns, or null.
        unsafe {
            let mode = SDL_GetCurrentDisplayMode(SDL_GetDisplayForWindow(self.window));
            if mode.is_null() {
                0.0
            } else {
                (*mode).refresh_rate
            }
        }
    }

    /// Counts a game frame for `show_fps`: the rate over the last half second or more.
    fn count_fps(&mut self) {
        self.fps_frames += 1;
        let t = self.fps_since.elapsed().as_secs_f32();
        if t >= 0.5 {
            self.fps = self.fps_frames as f32 / t;
            self.fps_frames = 0;
            self.fps_since = Instant::now();
        }
    }

    fn reconfigure(&mut self) {
        let (w, h) = pixel_size(self.window);
        if (w, h) != (self.config.width, self.config.height) {
            self.config.width = w;
            self.config.height = h;
            if let Some(s) = &self.surface {
                s.configure(&self.device, &self.config);
            }
        }
    }

    /// Draws the prepared frame and presents it; false when nothing could be shown (minimised).
    fn present(&mut self) -> bool {
        let Some(surface) = &self.surface else {
            return false;
        };
        let texture = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                surface.configure(&self.device, &self.config);
                return false;
            }
            _ => return false,
        };
        let view = texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let target = Target {
            view: &view,
            width: self.config.width,
            height: self.config.height,
        };
        let camera = Camera {
            tilt: self.tilt.get(),
            depth: self.depth,
        };
        self.renderer.draw(
            &self.device,
            &self.queue,
            &mut encoder,
            &target,
            self.view,
            camera,
        );
        if let Some(px) = self.overlay() {
            self.renderer.draw_image(
                &self.device,
                &self.queue,
                &mut encoder,
                &target,
                self.view,
                &px,
                (crate::menu::W as u32, crate::menu::H as u32),
            );
        }
        // Over the menu too: on a touch screen the pad works it and the button closes it.
        if let Some(t) = &self.touch {
            let circles = t.circles(
                target.width as f32,
                target.height as f32,
                self.menu_enabled || self.menu.is_some(),
                self.menu.is_some(),
                self.rewind && self.menu.is_none(),
            );
            self.renderer
                .draw_overlay(&self.queue, &mut encoder, &target, &circles);
        }
        self.queue.submit([encoder.finish()]);
        self.queue.present(texture);
        true
    }
}

/// The window's width at scale 1 for a view of shape `aspect`: the view's (16:9, 21:9), else the
/// screen's (`window` follows whatever the window is made).
fn window_width(aspect: crate::Aspect) -> i32 {
    aspect
        .ratio(None)
        .and_then(ViewRect::width_for)
        .map_or(EYE_W as i32, i32::from)
}

/// The program's icon on the window (and the task bar).
fn set_icon(window: *mut SDL_Window) {
    let mut px = crate::icon::rgba(64);
    // SAFETY: the surface points at `px` (64 × 64 RGBA, alive across the calls); SDL copies the
    // icon, and the surface is destroyed before `px` goes.
    unsafe {
        let s = SDL_CreateSurfaceFrom(
            64,
            64,
            SDL_PIXELFORMAT_RGBA32,
            px.as_mut_ptr().cast(),
            64 * 4,
        );
        if !s.is_null() {
            SDL_SetWindowIcon(window, s);
            SDL_DestroySurface(s);
        }
    }
}

/// The keys' names as scancodes; a name SDL does not know is reported and left out.
fn scancodes(keys: &[(String, Button)]) -> Vec<(SDL_Scancode, Button)> {
    keys.iter()
        .filter_map(|(name, button)| {
            let c = CString::new(name.as_str()).ok()?;
            // SAFETY: a NUL-terminated string; SDL only reads it.
            let sc = unsafe { SDL_GetScancodeFromName(c.as_ptr()) };
            if sc == SDL_SCANCODE_UNKNOWN {
                eprintln!("settings: no key is called {name:?}");
                return None;
            }
            Some((sc, *button))
        })
        .collect()
}

impl Window {
    /// `RC_WINDOW_SHOT`: this frame as the window shows it (its size, view, tilt and touch
    /// buttons), as PNG.
    fn save_shot(&mut self, scene: &Scene) {
        let Some((_, path)) = self.shot.clone() else {
            return;
        };
        let (w, h) = (self.config.width, self.config.height);
        let menu = self.overlay();
        let r = self
            .shot_renderer
            .get_or_insert_with(|| Renderer::new(&self.device, crate::offscreen::FORMAT));
        r.integer_scale = self.renderer.integer_scale;
        r.smooth = self.renderer.smooth;
        r.gray = self.renderer.gray;
        let camera = Camera {
            tilt: self.tilt.get(),
            depth: self.depth,
        };
        let circles = self.touch.as_ref().map_or(Vec::new(), |t| {
            t.circles(
                w as f32,
                h as f32,
                self.menu_enabled || self.menu.is_some(),
                self.menu.is_some(),
                self.rewind && self.menu.is_none(),
            )
        });
        let image = menu
            .as_deref()
            .map(|px| (px, crate::menu::W as u32, crate::menu::H as u32));
        let px = crate::offscreen::draw_to_pixels(
            &self.device,
            &self.queue,
            r,
            scene,
            self.view,
            camera,
            &circles,
            image,
            w,
            h,
        );
        let png = crate::png::encode_rgba(w as usize, h as usize, &px);
        match std::fs::write(&path, png) {
            Ok(()) => eprintln!("RC_WINDOW_SHOT: {path} ({w} x {h})"),
            Err(e) => eprintln!("RC_WINDOW_SHOT: {path}: {e}"),
        }
    }
}

fn pixel_size(window: *mut SDL_Window) -> (u32, u32) {
    let (mut w, mut h) = (0, 0);
    // SAFETY: the window is alive; SDL writes the two ints.
    unsafe { SDL_GetWindowSizeInPixels(window, &mut w, &mut h) };
    (w.max(1) as u32, h.max(1) as u32)
}

/// A stereo stream at the VSU's rate; SDL converts it to the device's.
fn open_audio() -> *mut SDL_AudioStream {
    // SAFETY: plain SDL calls; the stream (or null) is owned by the Window, destroyed in Drop.
    unsafe {
        if !SDL_InitSubSystem(SDL_INIT_AUDIO) {
            return std::ptr::null_mut();
        }
        let spec = SDL_AudioSpec {
            format: SDL_AUDIO_S16,
            channels: 2,
            freq: AUDIO_RATE as i32,
        };
        let s = SDL_OpenAudioDeviceStream(
            SDL_AUDIO_DEVICE_DEFAULT_PLAYBACK,
            &spec,
            None,
            std::ptr::null_mut(),
        );
        if s.is_null() {
            eprintln!("{}", error("no sound: SDL_OpenAudioDeviceStream"));
        } else {
            SDL_ResumeAudioStreamDevice(s);
        }
        s
    }
}

/// The first haptic device that rumbles (on a phone its vibrator: SDL lists Android's), or null.
fn open_vibrator() -> *mut SDL_Haptic {
    // SAFETY: SDL calls on the main thread; the list is freed, a device that cannot rumble closed.
    unsafe {
        if !SDL_InitSubSystem(SDL_INIT_HAPTIC) {
            return std::ptr::null_mut();
        }
        let mut n = 0;
        let ids = SDL_GetHaptics(&mut n);
        if ids.is_null() {
            return std::ptr::null_mut();
        }
        let mut found = std::ptr::null_mut();
        for i in 0..usize::try_from(n).unwrap_or(0) {
            let h = SDL_OpenHaptic(*ids.add(i));
            if h.is_null() {
                continue;
            }
            if SDL_InitHapticRumble(h) {
                found = h;
                break;
            }
            SDL_CloseHaptic(h);
        }
        SDL_free(ids.cast());
        found
    }
}

impl Host for Window {
    /// Every gamepad's two motors, else on a touch screen the device's vibrator; nothing while
    /// fast forward runs or the menu is open.
    fn rumble(&mut self, r: crate::Rumble) {
        if !self.rumble || self.fast || self.menu.is_some() {
            return;
        }
        let scale = |x: f32| (x.clamp(0.0, 1.0) * 65535.0) as u16;
        let mut pads = 0;
        for &(_, p) in &self.gamepads {
            // SAFETY: `p` is an open gamepad.
            if unsafe { SDL_RumbleGamepad(p, scale(r.low), scale(r.high), r.ms) } {
                pads += 1;
            }
        }
        if pads > 0 || !self.touch.as_ref().is_some_and(|t| t.shown) {
            return;
        }
        if !self.vibrator_tried {
            self.vibrator_tried = true;
            self.vibrator = open_vibrator();
        }
        if !self.vibrator.is_null() {
            // SAFETY: the vibrator was opened and its rumble set up in `open_vibrator`.
            unsafe { SDL_PlayHapticRumble(self.vibrator, r.low.max(r.high), r.ms) };
        }
    }

    fn audio(&mut self, samples: &[i16]) {
        if self.audio.is_null() || samples.is_empty() {
            return;
        }
        // SAFETY: the stream is alive; SDL copies the samples.
        unsafe {
            // Keep about three frames queued: play a little faster when more piles up, slower
            // when it runs low (at most one percent), so the clocks never drift apart.
            let bytes_per_frame = (AUDIO_RATE as f32 / 50.0) * 4.0;
            let queued = SDL_GetAudioStreamQueued(self.audio).max(0) as f32;
            if queued > bytes_per_frame * 12.0 {
                SDL_ClearAudioStream(self.audio);
            }
            let off = ((queued / bytes_per_frame) - 3.0) / 3.0;
            SDL_SetAudioStreamFrequencyRatio(self.audio, 1.0 + 0.01 * off.clamp(-1.0, 1.0));
            let scaled: Vec<i16>;
            let samples = if self.volume < 1.0 {
                let v = self.volume;
                scaled = samples.iter().map(|&x| (f32::from(x) * v) as i16).collect();
                &scaled[..]
            } else {
                samples
            };
            SDL_PutAudioStreamData(
                self.audio,
                samples.as_ptr().cast(),
                (samples.len() * 2) as i32,
            );
        }
    }

    fn frame(&mut self, scene: &Scene) -> Input {
        self.frames += 1;
        self.count_fps();
        if self.menu_at == Some(self.frames) && self.menu_enabled {
            self.menu = Some(self.new_menu());
        }
        // The menu is open: the game waits (this frame is shown under it) until it closes.
        if self.menu.is_some() {
            self.renderer.prepare(&self.device, &self.queue, scene);
            self.renderer.behind = 0.0;
            let shot_now = self.shot.as_ref().is_some_and(|(n, _)| *n == self.frames);
            if shot_now {
                self.save_shot(scene);
            }
            while self.menu.is_some() && !self.quit {
                self.events();
                let shown = self.present();
                if !shown || !self.vsync {
                    std::thread::sleep(Duration::from_millis(16));
                }
                if shot_now {
                    // A scripted look at the menu: close it again after the shot.
                    self.menu = None;
                }
            }
            if shot_now {
                self.shot = None;
            }
            self.next = Instant::now();
        }
        // The frames before the shot run unpaced and undrawn (but the last few).
        let to_shot = self
            .shot
            .as_ref()
            .is_some_and(|(n, _)| self.frames + 4 < *n);
        if !to_shot {
            self.renderer.prepare(&self.device, &self.queue, scene);
        }
        if self.shot.as_ref().is_some_and(|(n, _)| *n == self.frames) {
            self.save_shot(scene);
        }
        let frame = Duration::from_nanos(FRAME_NANOS);
        self.next += frame;
        let now = Instant::now();
        if now > self.next + frame * 5 {
            // Far behind (a pause, a slow start): start counting again.
            self.next = now + frame;
        }
        loop {
            self.events();
            let input = self.input();
            if to_shot {
                // Not even presented (presenting waits for the display), and the pacing starts
                // again from here.
                self.next = Instant::now();
                return input;
            }
            if self.quit || input.fast_forward {
                self.renderer.behind = 0.0;
                self.present();
                return input;
            }
            // Smooth motion: each refresh shows the motion as far as the time has come between
            // the frame before (when this one began: a frame behind) and this one.
            self.renderer.behind = if self.interpolate && self.vsync {
                let into = Instant::now().saturating_duration_since(self.next - frame);
                1.0 - (into.as_secs_f32() / frame.as_secs_f32()).min(1.0)
            } else {
                0.0
            };
            let shown = self.present();
            let now = Instant::now();
            if now >= self.next {
                return input;
            }
            // Without vsync presenting returns at once: one picture per game frame, then wait
            // (the input is read again when the frame is due).
            if !shown || !self.vsync {
                std::thread::sleep(self.next - now);
                self.events();
                return self.input();
            }
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.surface = None;
        // SAFETY: everything below was made by SDL in `open` or `events` and is released once;
        // the surface that used the window and its Metal view is gone.
        unsafe {
            for &(_, p) in &self.gamepads {
                SDL_CloseGamepad(p);
            }
            for &s in &self.sensors {
                SDL_CloseSensor(s);
            }
            if !self.vibrator.is_null() {
                SDL_CloseHaptic(self.vibrator);
            }
            if !self.audio.is_null() {
                SDL_DestroyAudioStream(self.audio);
            }
            if !self.handles.metal_view.is_null() {
                SDL_Metal_DestroyView(self.handles.metal_view);
            }
            SDL_DestroyWindow(self.window);
            SDL_Quit();
        }
    }
}

/// A file of the APK's assets (Android), read through SDL.
#[cfg(target_os = "android")]
pub fn load_asset(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    let not_found = || std::io::Error::from(std::io::ErrorKind::NotFound);
    let name = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| not_found())?;
    // SAFETY: SDL returns a buffer of `len` bytes it allocated (copied, then freed) or null.
    unsafe {
        let mut len = 0usize;
        let p = SDL_LoadFile(name.as_ptr(), &mut len);
        if p.is_null() {
            return Err(not_found());
        }
        let v = std::slice::from_raw_parts(p.cast::<u8>(), len).to_vec();
        SDL_free(p);
        Ok(v)
    }
}

/// SDL's per-user directory for this program, created if needed.
pub fn user_dir() -> Option<PathBuf> {
    // SAFETY: SDL returns a string it allocated (freed here) or null.
    unsafe {
        let p = SDL_GetPrefPath(
            c"GameRecomp".as_ptr(),
            c"WarioLandVirtualBoyRecomp".as_ptr(),
        );
        if p.is_null() {
            return None;
        }
        let s = CStr::from_ptr(p).to_string_lossy().into_owned();
        SDL_free(p.cast());
        Some(PathBuf::from(s))
    }
}
