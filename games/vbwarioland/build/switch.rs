// SPDX-License-Identifier: MIT
//! The Switch program's icon (feature `nro-info`): the program's own icon (`platform/src/icon.rs`)
//! at 256 × 256 on white, written as `icon.jpg` into the build script's output folder, where
//! `tools/build-switch` takes it for elf2nro (the homebrew menu shows a JPEG of that size). As
//! WarioLand3Recomp's, which renders its SVG.

use std::path::Path;

const SIZE: u32 = 256;

pub fn icon(manifest: &Path, out: &Path) {
    let icon_code = manifest.join("../../platform/src/icon.rs");
    println!("cargo::rerun-if-changed={}", icon_code.display());
    // Over white: each pixel's colour weighted by its coverage.
    let rgb: Vec<u8> = crate::icon::rgba(SIZE)
        .iter()
        .flat_map(|&p| {
            let a = p >> 24;
            let over = |c: u32| ((c * a + 255 * (255 - a)) / 255) as u8;
            [
                over(p & 0xff),
                over((p >> 8) & 0xff),
                over((p >> 16) & 0xff),
            ]
        })
        .collect();
    let path = out.join("icon.jpg");
    let encoder = jpeg_encoder::Encoder::new_file(&path, 92).expect("icon.jpg");
    encoder
        .encode(&rgb, SIZE as u16, SIZE as u16, jpeg_encoder::ColorType::Rgb)
        .expect("the icon as JPEG");
}
