// SPDX-License-Identifier: MIT
//! The converter (docs/PLAN.md, M7): the player's dump (and colour pack) and a shell template
//! become a package for a system, on the player's machine.
//!
//! A template is the shell program built by CI for a system, without lifted code and with SDL3
//! linked statically: it finds the dump and the colour pack in `data/` beside itself and runs the
//! game (on the interpreter until the converter also makes native code, `rc-emit-native`). The
//! packages: a folder in a zip (Windows, Linux), an app bundle in a zip (macOS).

pub mod zip;

/// The systems a package can be made for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Linux,
    LinuxArm64,
    Windows,
    WindowsArm64,
    Macos,
}

impl System {
    pub fn from_name(s: &str) -> Option<System> {
        Some(match s {
            "linux" => System::Linux,
            "linux-arm64" => System::LinuxArm64,
            "windows" => System::Windows,
            "windows-arm64" => System::WindowsArm64,
            "macos" => System::Macos,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            System::Linux => "linux",
            System::LinuxArm64 => "linux-arm64",
            System::Windows => "windows",
            System::WindowsArm64 => "windows-arm64",
            System::Macos => "macos",
        }
    }
}

/// What goes into a package.
pub struct Input<'a> {
    /// File and folder names (`VBWarioLand`).
    pub stem: &'a str,
    pub title: &'a str,
    /// The shell program for the system.
    pub shell: &'a [u8],
    /// The dump and its file name.
    pub rom: (&'a str, &'a [u8]),
    /// The colour pack and its file name, if the player has it.
    pub colorpack: Option<(&'a str, &'a [u8])>,
}

/// The package as a zip file.
pub fn package(system: System, input: &Input<'_>) -> Vec<u8> {
    let mut z = zip::Writer::default();
    let stem = input.stem;
    match system {
        System::Macos => {
            let app = format!("{stem}.app/Contents");
            z.add(
                &format!("{app}/Info.plist"),
                info_plist(input).as_bytes(),
                false,
            );
            z.add(&format!("{app}/MacOS/{stem}"), input.shell, true);
            z.add(
                &format!("{app}/MacOS/data/{}", input.rom.0),
                input.rom.1,
                false,
            );
            if let Some((name, bytes)) = input.colorpack {
                z.add(&format!("{app}/MacOS/data/{name}"), bytes, false);
            }
        }
        _ => {
            let exe = if matches!(system, System::Windows | System::WindowsArm64) {
                format!("{}.exe", stem.to_lowercase())
            } else {
                stem.to_lowercase()
            };
            z.add(&format!("{stem}/{exe}"), input.shell, true);
            z.add(&format!("{stem}/data/{}", input.rom.0), input.rom.1, false);
            if let Some((name, bytes)) = input.colorpack {
                z.add(&format!("{stem}/data/{name}"), bytes, false);
            }
        }
    }
    z.finish()
}

fn info_plist(input: &Input<'_>) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key><string>{stem}</string>
  <key>CFBundleIdentifier</key><string>io.github.gamerecomp.{lower}</string>
  <key>CFBundleName</key><string>{title}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>{version}</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
"#,
        stem = input.stem,
        lower = input.stem.to_lowercase(),
        title = input.title,
        version = env!("CARGO_PKG_VERSION"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_hold_the_shell_and_the_files() {
        let input = Input {
            stem: "Game",
            title: "A Game",
            shell: b"program",
            rom: ("game.vb", b"rom bytes"),
            colorpack: Some(("game.vbcp", b"colours")),
        };
        let z = package(System::Linux, &input);
        let names = zip::names(&z);
        assert_eq!(
            names,
            ["Game/game", "Game/data/game.vb", "Game/data/game.vbcp"]
        );
        let z = package(System::Windows, &input);
        assert_eq!(zip::names(&z)[0], "Game/game.exe");
        let z = package(System::Macos, &input);
        assert!(zip::names(&z).contains(&"Game.app/Contents/MacOS/Game".to_string()));
    }
}
