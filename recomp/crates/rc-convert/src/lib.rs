// SPDX-License-Identifier: MIT
//! The converter (docs/PLAN.md, M7): a shell template and the player's own files become a package
//! for a system, on the player's machine, with no compiler.
//!
//! - [`make_template`]: a shell (the program built by CI for a system, without lifted code, SDL3
//!   linked in) as a template zip. CI makes one per system (`recomp template`).
//! - [`template`]: read one.
//! - [`package`]: the template's files with the player's dump as `data/VBWarioLand.vb` and the
//!   colour pack, if they have it, under its own name: one `.exe` with the files appended
//!   (Windows, [`bundle`]), a zip (Linux without AppImage, macOS's app bundle), an AppImage (Linux: one file holding everything), an APK (Android,
//!   signed with the converter's key), an IPA (iOS, for sideloading tools that sign it) or a
//!   homebrew program (the Switch: the code inside the program, the files in its RomFS, [`nro`]).
//!
//! The shell finds its files in `data/` beside itself (Windows: inside itself; Android: in the
//! APK's assets). Nothing here touches the file system: the caller reads
//! and writes, so the crate can also run on a converter page in the browser. The zip, APK,
//! SquashFS and Mach-O writers come from WarioLand3Recomp (MIT, the same toolchain).

pub mod apk;
pub mod bundle;
pub mod macho;
pub mod nro;
pub mod section;
pub mod squashfs;
pub mod zip;

pub type Error = String;

/// The program's name in packages, and the folder it sits in.
pub const STEM: &str = "VBWarioLand";

/// The dump's name in a package's `data/` (the shell finds any pinned dump there; Android looks
/// for this name in the assets).
pub const ROM_NAME: &str = "VBWarioLand.vb";

/// The systems a package can be made for (`platforms.json`).
pub const SYSTEMS: [&str; 8] = [
    "linux",
    "linux-arm64",
    "windows",
    "windows-arm64",
    "macos",
    "android",
    "ios",
    "switch",
];

/// The repository's `platforms.json`: which systems are offered (a system switched off there is
/// refused, its code kept).
const PLATFORMS: &str = include_str!("../../../../platforms.json");

/// Whether packages are made for `system` (`"name": true` in `platforms.json`).
pub fn enabled(system: &str) -> bool {
    PLATFORMS
        .lines()
        .filter_map(|l| l.trim().trim_end_matches(',').split_once(':'))
        .any(|(k, v)| k.trim().trim_matches('"') == system && v.trim() == "true")
}

fn check_enabled(system: &str) -> Result<(), Error> {
    if SYSTEMS.contains(&system) && !enabled(system) {
        return Err(format!(
            "{system}: switched off (platforms.json; docs/PLAN.md, decision log)"
        ));
    }
    Ok(())
}

/// What an AppImage template holds besides the shell: the AppImage runtime for its machine (the
/// type2-runtime's `runtime-<arch>`) and the icon (SVG).
pub struct AppImageParts<'a> {
    pub runtime: &'a [u8],
    pub icon_svg: &'a [u8],
}

/// Where an AppImage template keeps the runtime (outside the AppDir).
const APPIMAGE_RUNTIME: &str = "appimage/runtime";
/// The marker every template has in its `data/`, naming its system.
const SYSTEM_FILE: &str = "system";

/// The licences of what the shell is made of, in every template and so in every package
/// (`recomp licenses`).
pub const LICENSES_NAME: &str = "LICENSES.txt";

/// A template: the shell `shell_name` (its bytes) for `system`, with `licenses` (as
/// [`LICENSES_NAME`] beside the program, in the app bundle, or in the APK's assets). With `appimage` (Linux) the
/// package becomes an AppImage; an Android shell is an APK already (`tools/build-android`); an
/// iOS shell is the program, put into an app. `icons`: the iOS app's PNGs ([`IOS_ICON_SIZES`]),
/// or for macOS the bundle's `.icns`.
pub fn make_template(
    system: &str,
    shell_name: &str,
    shell: &[u8],
    appimage: Option<AppImageParts<'_>>,
    icons: &[(String, Vec<u8>)],
    licenses: &[u8],
) -> Result<Vec<u8>, Error> {
    check_enabled(system)?;
    if !SYSTEMS.contains(&system) {
        return Err(format!(
            "unknown system {system:?} ({})",
            SYSTEMS.join(", ")
        ));
    }
    let io = |e: std::io::Error| e.to_string();
    if system == "android" {
        // The shell is an APK: its entries, and assets/data/ for the dump.
        let entries = zip::read_stored(shell)?;
        if !entries.iter().any(|e| e.name == "AndroidManifest.xml") {
            return Err("an Android shell is an APK (tools/build-android)".into());
        }
        let mut z = zip::ZipWriter::new(Vec::new());
        for e in &entries {
            if e.is_dir {
                z.dir(&e.name).map_err(io)?;
            } else {
                z.file(&e.name, e.mode, &e.data).map_err(io)?;
            }
        }
        if !entries.iter().any(|e| e.name == "assets/") {
            z.dir("assets/").map_err(io)?;
        }
        z.file(&format!("assets/{LICENSES_NAME}"), 0o644, licenses)
            .map_err(io)?;
        return finish_data(z, "assets/", system);
    }
    let root = format!("{STEM}/");
    let mut z = zip::ZipWriter::new(Vec::new());
    if let Some(a) = &appimage {
        if !system.starts_with("linux") {
            return Err(format!("an AppImage is for Linux, not {system}"));
        }
        let id = STEM.to_ascii_lowercase();
        z.dir("appimage/").map_err(io)?;
        z.file(APPIMAGE_RUNTIME, 0o755, a.runtime).map_err(io)?;
        z.dir(&root).map_err(io)?;
        z.file(&format!("{root}AppRun"), 0o755, shell).map_err(io)?;
        let desktop = format!(
            "[Desktop Entry]\nType=Application\nName=Virtual Boy Wario Land\n\
             Comment=Virtual Boy Wario Land, recompiled from your own cartridge\n\
             Exec=AppRun\nIcon={id}\nCategories=Game;\nTerminal=false\n"
        );
        z.file(&format!("{root}{id}.desktop"), 0o644, desktop.as_bytes())
            .map_err(io)?;
        z.file(&format!("{root}{id}.svg"), 0o644, a.icon_svg)
            .map_err(io)?;
        z.file(&format!("{root}{LICENSES_NAME}"), 0o644, licenses)
            .map_err(io)?;
    } else if system == "switch" {
        // A homebrew program with an empty code section; kept deflated (the section is 16 MiB
        // of zeros).
        nro::code_space(shell)?;
        if !shell_name.ends_with(".nro") {
            return Err(format!("{shell_name}: a Switch shell is a .nro"));
        }
        z.dir(&root).map_err(io)?;
        z.file_deflated(&format!("{root}{shell_name}"), 0o644, shell)
            .map_err(io)?;
        z.file(&format!("{root}{LICENSES_NAME}"), 0o644, licenses)
            .map_err(io)?;
    } else if system == "ios" {
        let app = format!("Payload/{STEM}.app/");
        z.dir("Payload/").map_err(io)?;
        z.dir(&app).map_err(io)?;
        z.file(
            &format!("{app}Info.plist"),
            0o644,
            ios_info_plist(shell_name, !icons.is_empty()).as_bytes(),
        )
        .map_err(io)?;
        z.file(&format!("{app}{shell_name}"), 0o755, shell)
            .map_err(io)?;
        for (name, png) in icons {
            z.file(&format!("{app}{name}"), 0o644, png).map_err(io)?;
        }
        z.file(&format!("{app}{LICENSES_NAME}"), 0o644, licenses)
            .map_err(io)?;
        return finish_data(z, &app, system);
    } else if system == "macos" {
        let app = format!("{STEM}.app/");
        z.dir(&app).map_err(io)?;
        z.dir(&format!("{app}Contents/")).map_err(io)?;
        let icns = icons.iter().find(|(n, _)| n.ends_with(".icns"));
        z.file(
            &format!("{app}Contents/Info.plist"),
            0o644,
            info_plist(shell_name, icns.map(|(n, _)| n.as_str())).as_bytes(),
        )
        .map_err(io)?;
        let resources = format!("{app}Contents/Resources/");
        z.dir(&resources).map_err(io)?;
        if let Some((name, bytes)) = icns {
            z.file(&format!("{resources}{name}"), 0o644, bytes)
                .map_err(io)?;
        }
        z.file(&format!("{resources}{LICENSES_NAME}"), 0o644, licenses)
            .map_err(io)?;
        let macos = format!("{app}Contents/MacOS/");
        z.dir(&macos).map_err(io)?;
        z.file(&format!("{macos}{shell_name}"), 0o755, shell)
            .map_err(io)?;
        return finish_data(z, &macos, system);
    } else {
        z.dir(&root).map_err(io)?;
        z.file(&format!("{root}{shell_name}"), 0o755, shell)
            .map_err(io)?;
        z.file(&format!("{root}{LICENSES_NAME}"), 0o644, licenses)
            .map_err(io)?;
    }
    finish_data(z, &root, system)
}

/// A template's `data/` below `root`, with the file naming its system.
fn finish_data(mut z: zip::ZipWriter<Vec<u8>>, root: &str, system: &str) -> Result<Vec<u8>, Error> {
    let io = |e: std::io::Error| e.to_string();
    z.dir(&format!("{root}data/")).map_err(io)?;
    z.file(
        &format!("{root}data/{SYSTEM_FILE}"),
        0o644,
        format!("{system}\n").as_bytes(),
    )
    .map_err(io)?;
    z.finish().map_err(io)
}

fn info_plist(program: &str, icon: Option<&str>) -> String {
    let icon = icon.map_or(String::new(), |i| {
        format!("  <key>CFBundleIconFile</key><string>{i}</string>\n")
    });
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>{program}</string>
  <key>CFBundleIdentifier</key><string>io.github.gamerecomp.vbwarioland</string>
  <key>CFBundleName</key><string>VB Wario Land</string>
  <key>CFBundleDisplayName</key><string>Virtual Boy Wario Land</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleVersion</key><string>{version}</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.games</string>
  <key>NSHighResolutionCapable</key><true/>
{icon}</dict>
</plist>
"#,
        version = env!("CARGO_PKG_VERSION"),
    )
}

/// The iOS app's icons (PNG names and sizes).
pub const IOS_ICON_SIZES: [(&str, u32); 4] = [
    ("AppIcon60x60@2x.png", 120),
    ("AppIcon60x60@3x.png", 180),
    ("AppIcon76x76@2x~ipad.png", 152),
    ("AppIcon83.5x83.5@2x~ipad.png", 167),
];

fn ios_info_plist(program: &str, icons: bool) -> String {
    let icons = if icons {
        "  <key>CFBundleIcons</key><dict><key>CFBundlePrimaryIcon</key><dict>\
         <key>CFBundleIconFiles</key><array><string>AppIcon60x60</string></array>\
         </dict></dict>\n  <key>CFBundleIcons~ipad</key><dict><key>CFBundlePrimaryIcon</key><dict>\
         <key>CFBundleIconFiles</key><array><string>AppIcon60x60</string>\
         <string>AppIcon76x76</string><string>AppIcon83.5x83.5</string></array>\
         </dict></dict>\n"
    } else {
        ""
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>{program}</string>
  <key>CFBundleIdentifier</key><string>io.github.gamerecomp.vbwarioland</string>
  <key>CFBundleName</key><string>VB Wario Land</string>
  <key>CFBundleDisplayName</key><string>Virtual Boy Wario Land</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>CFBundleVersion</key><string>{version}</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>CFBundleSupportedPlatforms</key><array><string>iPhoneOS</string></array>
  <key>LSRequiresIPhoneOS</key><true/>
  <key>MinimumOSVersion</key><string>14.0</string>
  <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
  <key>UIRequiredDeviceCapabilities</key><array><string>arm64</string></array>
  <key>UILaunchScreen</key><dict/>
  <key>UIRequiresFullScreen</key><true/>
  <key>UIStatusBarHidden</key><true/>
  <key>UISupportedInterfaceOrientations</key><array><string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string></array>
  <key>UISupportedInterfaceOrientations~ipad</key><array><string>UIInterfaceOrientationLandscapeLeft</string><string>UIInterfaceOrientationLandscapeRight</string></array>
  <key>GCSupportsControllerUserInteraction</key><true/>
  <key>UIFileSharingEnabled</key><true/>
  <key>LSSupportsOpeningDocumentsInPlace</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.games</string>
{icons}</dict>
</plist>
"#,
        version = env!("CARGO_PKG_VERSION"),
    )
}

/// A read template.
#[derive(Debug)]
pub struct Template<'a> {
    pub entries: Vec<zip::StoredEntry<'a>>,
    /// The `data/` directory's path in the zip, ending in `/`.
    pub data: String,
    pub system: String,
    pub apk: bool,
    pub appimage: bool,
    /// A Windows template: the package is its program with the files appended ([`bundle`]).
    pub exe: bool,
}

pub fn template(bytes: &[u8]) -> Result<Template<'_>, Error> {
    let entries = zip::read_stored(bytes)?;
    let data = entries
        .iter()
        .find(|e| e.is_dir && (e.name == "data/" || e.name.ends_with("/data/")))
        .map(|e| e.name.clone())
        .ok_or("shell template: no data/ directory")?;
    let system = entries
        .iter()
        .find(|e| e.name == format!("{data}{SYSTEM_FILE}"))
        .map(|e| String::from_utf8_lossy(&e.data).trim().to_string())
        .ok_or("shell template: no data/system (made by `recomp template`?)")?;
    let apk = entries.iter().any(|e| e.name == "AndroidManifest.xml");
    let appimage = entries.iter().any(|e| e.name == APPIMAGE_RUNTIME);
    let exe = system.starts_with("windows") && exe_program(&entries, &data).is_some();
    Ok(Template {
        entries,
        data,
        system,
        apk,
        appimage,
        exe,
    })
}

/// A template's Windows program: the `.exe` beside its `data/`.
fn exe_program<'e, 'a>(
    entries: &'e [zip::StoredEntry<'a>],
    data: &str,
) -> Option<&'e zip::StoredEntry<'a>> {
    let root = data.strip_suffix("data/")?;
    entries.iter().find(|e| {
        !e.is_dir
            && e.name.strip_prefix(root).is_some_and(|n| !n.contains('/'))
            && e.name.to_ascii_lowercase().ends_with(".exe")
    })
}

/// The package's file name for a template's system.
pub fn package_name(tpl: &Template<'_>) -> String {
    let ext = if tpl.apk {
        "apk"
    } else if tpl.appimage {
        "AppImage"
    } else if tpl.system == "ios" {
        "ipa"
    } else if tpl.system == "switch" {
        "nro"
    } else if tpl.exe {
        "exe"
    } else {
        "zip"
    };
    format!("{STEM}-{}.{ext}", tpl.system)
}

/// The package: the template's files (but the system marker), the dump as
/// `data/VBWarioLand.vb`, the colour pack under its own name and the native code as
/// `data/code-<target>.bin` (`code`: target name, blob; iOS: in the program's own section, as it
/// runs only signed code).
pub fn package(
    tpl: &Template<'_>,
    rom: &[u8],
    colorpack: Option<(&str, &[u8])>,
    code: &[(&str, &[u8])],
) -> Result<Vec<u8>, Error> {
    check_enabled(&tpl.system)?;
    let io = |e: std::io::Error| e.to_string();
    let marker = format!("{}{SYSTEM_FILE}", tpl.data);
    let mut files: Vec<(String, &[u8])> = vec![(format!("{}{ROM_NAME}", tpl.data), rom)];
    let in_program = tpl.system == "ios" || tpl.system == "switch";
    if !in_program {
        for (target, blob) in code {
            files.push((format!("{}code-{target}.bin", tpl.data), blob));
        }
    }
    // iOS: the code goes into the program's own section (iOS runs only signed code).
    let program = (tpl.system == "ios" && !code.is_empty())
        .then(|| {
            tpl.entries.iter().find(|e| {
                !e.is_dir
                    && e.name.starts_with("Payload/")
                    && e.mode & 0o111 != 0
                    && !e.name.ends_with(".png")
            })
        })
        .flatten();
    let filled = match program {
        Some(p) => {
            let named: Vec<(String, &[u8])> =
                code.iter().map(|(t, b)| (t.to_string(), *b)).collect();
            Some((p.name.clone(), macho::fill(&p.data, &named)?))
        }
        None => None,
    };
    if let Some((name, bytes)) = colorpack {
        if name.contains('/') || name.contains('\\') {
            return Err(format!("{name}: a file name, not a path"));
        }
        files.push((format!("{}{name}", tpl.data), bytes));
    }
    if tpl.system == "switch" {
        return switch(tpl, &files, code);
    }
    if tpl.appimage {
        return appimage(tpl, &files);
    }
    if tpl.exe {
        return exe(tpl, &files);
    }
    if tpl.apk {
        let key = apk::ApkKey::builtin();
        let mut z = zip::ZipWriter::new(apk::Chunked::new(Vec::new()));
        for e in &tpl.entries {
            if e.is_dir || e.name == marker {
                continue;
            }
            z.file_aligned(&e.name, e.mode, &e.data, 4).map_err(io)?;
        }
        for (name, data) in &files {
            z.file_aligned(name, 0o644, data, 4).map_err(io)?;
        }
        return apk::finish(z, &key).map_err(io);
    }
    let mut z = zip::ZipWriter::new(Vec::new());
    for e in &tpl.entries {
        if e.name == marker {
            continue;
        }
        if e.is_dir {
            z.dir(&e.name).map_err(io)?;
        } else if let Some((_, bytes)) = filled.as_ref().filter(|(n, _)| *n == e.name) {
            z.file(&e.name, e.mode, bytes).map_err(io)?;
        } else {
            z.file(&e.name, e.mode, &e.data).map_err(io)?;
        }
    }
    for (name, data) in &files {
        z.file(name, 0o644, data).map_err(io)?;
    }
    z.finish().map_err(io)
}

/// One Switch program (homebrew, `.nro`): the template's program with the native code in its own
/// section (homebrew may make no memory executable) and the files in its RomFS by their names
/// (the dump, the colour pack, `LICENSES.txt`), as WarioLand3Recomp's ([`nro`]).
fn switch(
    tpl: &Template<'_>,
    files: &[(String, &[u8])],
    code: &[(&str, &[u8])],
) -> Result<Vec<u8>, Error> {
    let root = tpl.data.strip_suffix("data/").unwrap_or_default();
    let program = tpl
        .entries
        .iter()
        .find(|e| {
            !e.is_dir
                && e.name.strip_prefix(root).is_some_and(|n| !n.contains('/'))
                && e.name.to_ascii_lowercase().ends_with(".nro")
        })
        .ok_or("Switch template: no program")?;
    let marker = format!("{}{SYSTEM_FILE}", tpl.data);
    let mut inside: Vec<(&str, &[u8])> = Vec::new();
    for (name, data) in files {
        inside.push((name.strip_prefix(&tpl.data).unwrap_or(name), data));
    }
    for e in &tpl.entries {
        if !e.is_dir && e.name != program.name && e.name != marker {
            inside.push((e.name.strip_prefix(root).unwrap_or(&e.name), &e.data[..]));
        }
    }
    let named: Vec<(String, &[u8])> = code.iter().map(|(t, b)| (t.to_string(), *b)).collect();
    nro::fill(&program.data, &named, &inside)
}

/// One Windows program: the template's `.exe` with the other files appended ([`bundle`]), named
/// by their paths beside the program (`data/code-<target>.bin`, `data/VBWarioLand.vb`, the
/// colour pack, `LICENSES.txt`).
fn exe(tpl: &Template<'_>, files: &[(String, &[u8])]) -> Result<Vec<u8>, Error> {
    let program = exe_program(&tpl.entries, &tpl.data).ok_or("Windows template: no program")?;
    let root = tpl.data.strip_suffix("data/").unwrap_or_default();
    let marker = format!("{}{SYSTEM_FILE}", tpl.data);
    let mut inside: Vec<(&str, &[u8])> = Vec::new();
    for e in &tpl.entries {
        if e.is_dir || e.name == marker || e.name == program.name {
            continue;
        }
        inside.push((e.name.strip_prefix(root).unwrap_or(&e.name), &e.data[..]));
    }
    for (name, data) in files {
        inside.push((name.strip_prefix(root).unwrap_or(name), data));
    }
    bundle::append(&program.data, &inside)
}

/// An AppImage: the runtime, then a SquashFS image of the AppDir (the template's files below its
/// root, the dump and the colour pack).
fn appimage(tpl: &Template<'_>, files: &[(String, &[u8])]) -> Result<Vec<u8>, Error> {
    use squashfs::Node;
    use std::collections::BTreeMap;
    let io = |e: std::io::Error| e.to_string();
    let runtime = tpl
        .entries
        .iter()
        .find(|e| e.name == APPIMAGE_RUNTIME)
        .ok_or("AppImage template: no runtime")?;
    let root = tpl
        .data
        .trim_end_matches('/')
        .rsplit_once('/')
        .map_or(String::new(), |(r, _)| format!("{r}/"));
    let marker = format!("{}{SYSTEM_FILE}", tpl.data);
    let mut tree: BTreeMap<String, Node> = BTreeMap::new();
    let add_dirs = |tree: &mut BTreeMap<String, Node>, path: &str| {
        let mut at = String::new();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            if !at.is_empty() {
                at.push('/');
            }
            at.push_str(part);
            tree.entry(at.clone()).or_insert(Node::Dir);
        }
    };
    let mut contents: Vec<(String, &[u8])> = Vec::new();
    for e in &tpl.entries {
        let Some(rel) = e.name.strip_prefix(&root) else {
            continue;
        };
        if e.name == marker || rel.is_empty() {
            continue;
        }
        if e.is_dir {
            add_dirs(&mut tree, rel);
        } else {
            if let Some((parent, _)) = rel.rsplit_once('/') {
                add_dirs(&mut tree, parent);
            }
            let mode = (e.mode & 0o777) as u16;
            tree.insert(
                rel.to_string(),
                Node::File {
                    size: e.data.len() as u64,
                    mode: if mode == 0 { 0o644 } else { mode },
                },
            );
            contents.push((rel.to_string(), &e.data[..]));
        }
    }
    for (name, data) in files {
        let rel = name.strip_prefix(&root).unwrap_or(name).to_string();
        if let Some((parent, _)) = rel.rsplit_once('/') {
            add_dirs(&mut tree, parent);
        }
        tree.insert(
            rel.clone(),
            Node::File {
                size: data.len() as u64,
                mode: 0o644,
            },
        );
        contents.push((rel, data));
    }
    let mut out = runtime.data.to_vec();
    let mut sq = squashfs::SquashWriter::new(&mut out, tree).map_err(io)?;
    for (path, data) in &contents {
        sq.file(path, data).map_err(io)?;
    }
    sq.finish().map_err(io)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(z: &[u8]) -> Vec<String> {
        zip::read_stored(z)
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect()
    }

    #[test]
    fn a_windows_package_is_one_program_with_everything_inside() {
        let tpl = make_template(
            "windows",
            "vbwarioland.exe",
            b"MZ shell",
            None,
            &[],
            b"the licences",
        )
        .unwrap();
        let t = template(&tpl).unwrap();
        assert!(t.exe);
        assert_eq!(package_name(&t), "VBWarioLand-windows.exe");
        let pkg = package(
            &t,
            b"ROM",
            Some(("pack.vbcp", b"colours")),
            &[("x86_64-windows", b"CODE")],
        )
        .unwrap();
        assert!(pkg.starts_with(b"MZ shell"));
        let files = bundle::read(&pkg).unwrap();
        let get = |n: &str| files.iter().find(|(name, _)| name == n).map(|(_, d)| *d);
        assert_eq!(get("data/code-x86_64-windows.bin"), Some(&b"CODE"[..]));
        assert_eq!(get("data/VBWarioLand.vb"), Some(&b"ROM"[..]));
        assert_eq!(get("data/pack.vbcp"), Some(&b"colours"[..]));
        assert_eq!(get("LICENSES.txt"), Some(&b"the licences"[..]));
        assert_eq!(
            files.len(),
            4,
            "{:?}",
            files.iter().map(|f| &f.0).collect::<Vec<_>>()
        );
    }

    #[test]
    fn zip_packages_hold_the_shell_the_dump_and_the_pack() {
        let tpl = make_template(
            "linux",
            "vbwarioland",
            b"#!shell",
            None,
            &[],
            b"the licences",
        )
        .unwrap();
        let t = template(&tpl).unwrap();
        assert_eq!(t.system, "linux");
        let pkg = package(
            &t,
            b"ROM",
            Some(("pack.vbcp", b"colours")),
            &[("x86_64-sysv", b"CODE")],
        )
        .unwrap();
        let n = names(&pkg);
        assert!(n.contains(&"VBWarioLand/vbwarioland".to_string()));
        assert!(n.contains(&"VBWarioLand/data/VBWarioLand.vb".to_string()));
        assert!(n.contains(&"VBWarioLand/data/pack.vbcp".to_string()));
        // The licences go with the program.
        let lic = zip::read_stored(&pkg)
            .unwrap()
            .into_iter()
            .find(|e| e.name == "VBWarioLand/LICENSES.txt")
            .expect("LICENSES.txt in the package");
        assert_eq!(&lic.data[..], b"the licences");
        assert!(n.contains(&"VBWarioLand/data/code-x86_64-sysv.bin".to_string()));
        assert!(!n.iter().any(|x| x.ends_with("data/system")));
        let e = zip::read_stored(&pkg).unwrap();
        let shell = e
            .iter()
            .find(|e| e.name == "VBWarioLand/vbwarioland")
            .unwrap();
        assert_eq!(shell.mode & 0o111, 0o111, "the program stays executable");
        assert_eq!(package_name(&t), "VBWarioLand-linux.zip");
    }

    #[test]
    fn every_system_is_offered() {
        // platforms.json: macOS and iOS switched on again, the Switch added (2026-12-05).
        for sys in SYSTEMS {
            assert!(enabled(sys), "{sys}");
        }
        assert!(!enabled("dreamcast"));
    }

    #[test]
    fn a_switch_package_is_one_program_with_everything_inside() {
        let shell = nro::tests::program(0x4000, 0x2000);
        assert!(make_template("switch", "vbwarioland", &shell, None, &[], b"x").is_err());
        let tpl_bytes = make_template(
            "switch",
            "vbwarioland.nro",
            &shell,
            None,
            &[],
            b"the licences",
        )
        .unwrap();
        let tpl = template(&tpl_bytes).unwrap();
        assert_eq!(tpl.system, "switch");
        assert_eq!(package_name(&tpl), "VBWarioLand-switch.nro");
        let pkg = package(
            &tpl,
            b"ROM",
            Some(("pack.vbcp", b"PACK")),
            &[("arm64-linux", &[1, 2, 3])],
        )
        .unwrap();
        let (at, size) = nro::code_space(&shell).unwrap();
        let section = &pkg[at..at + size];
        assert_eq!(&section[..8], section::MAGIC);
        assert_eq!(&section[12..23], b"arm64-linux");
        let fs = nro::romfs_of(&pkg).unwrap();
        assert_eq!(nro::romfs_file(fs, ROM_NAME), Some(&b"ROM"[..]));
        assert_eq!(nro::romfs_file(fs, "pack.vbcp"), Some(&b"PACK"[..]));
        assert_eq!(
            nro::romfs_file(fs, LICENSES_NAME),
            Some(&b"the licences"[..])
        );
        assert_eq!(nro::romfs_file(fs, "system"), None, "the marker stays out");
        // Not a Switch shell.
        assert!(make_template("switch", "vbwarioland.nro", b"MZ", None, &[], b"").is_err());
    }

    #[test]
    fn an_appimage_is_the_runtime_then_a_squashfs() {
        let parts = AppImageParts {
            runtime: b"RUNTIME!",
            icon_svg: b"<svg/>",
        };
        let t = make_template("linux", "vbwarioland", b"prog", Some(parts), &[], b"").unwrap();
        let tt = template(&t).unwrap();
        assert!(tt.appimage);
        let img = package(&tt, b"ROM", None, &[]).unwrap();
        assert!(img.starts_with(b"RUNTIME!"));
        // SquashFS 4.0's magic right after the runtime.
        assert_eq!(&img[8..12], b"hsqs");
        assert_eq!(package_name(&tt), "VBWarioLand-linux.AppImage");
    }

    #[test]
    fn an_apk_is_signed() {
        // A minimal APK shell: the manifest and a library.
        let mut z = zip::ZipWriter::new(Vec::new());
        z.file("AndroidManifest.xml", 0o644, b"<manifest/>")
            .unwrap();
        z.file("lib/arm64-v8a/libmain.so", 0o644, b"ELF").unwrap();
        let shell = z.finish().unwrap();
        let t = make_template("android", "", &shell, None, &[], b"").unwrap();
        let tt = template(&t).unwrap();
        assert!(tt.apk);
        let apk = package(&tt, b"ROM", Some(("pack.vbcp", b"c")), &[]).unwrap();
        apk::verify(&mut std::io::Cursor::new(&apk)).unwrap();
        assert!(names(&apk).contains(&"assets/data/VBWarioLand.vb".into()));
        assert!(names(&apk).contains(&"assets/data/pack.vbcp".into()));
    }
}
