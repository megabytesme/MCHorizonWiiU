#![no_std]

pub mod accounts;
pub mod config;
pub mod launcher;
pub mod local_wire;
pub mod session;

#[cfg(horizon_wiiu_cafe)]
mod cafe;
#[cfg(horizon_wiiu_cafe)]
pub mod canvas;
#[cfg(horizon_wiiu_hosted)]
mod hosted;
#[cfg(all(horizon_wiiu_cafe, not(horizon_wiiu_hosted)))]
mod mock;

#[cfg(horizon_wiiu_unified_launcher)]
#[panic_handler]
fn unified_panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const ACCEPT: u32 = 4;
pub const BACK: u32 = 8;
pub const LEFT: u32 = 16;
pub const RIGHT: u32 = 32;
pub const ZL: u32 = 64;
pub const ZR: u32 = 128;
pub const BUTTON_Y: u32 = 256;

#[cfg(test)]
mod font_atlas_tests {
    const GLYPHS: &[u8] = include_bytes!("../themes/night/night-fonts.bin");
    const ATLAS: &[u8] = include_bytes!("../themes/night/night-atlas.rgba");
    const ATLAS_W: usize = 512;
    const ATLAS_H: usize = 512;
    const GLYPHS_PER_FACE: usize = 101;
    const FACE_COUNT: usize = 3;

    #[test]
    fn all_printable_ascii_and_ui_symbols_have_valid_glyphs_in_every_face() {
        assert_eq!(ATLAS.len(), ATLAS_W * ATLAS_H * 4);
        assert_eq!(GLYPHS.len(), FACE_COUNT * GLYPHS_PER_FACE * 10);

        for face in 0..FACE_COUNT {
            for slot in 0..GLYPHS_PER_FACE {
                let offset = (face * GLYPHS_PER_FACE + slot) * 10;
                let rec = &GLYPHS[offset..offset + 10];
                let x = u16::from_be_bytes([rec[0], rec[1]]) as usize;
                let y = u16::from_be_bytes([rec[2], rec[3]]) as usize;
                let w = rec[4] as usize;
                let h = rec[5] as usize;
                let advance = u16::from_be_bytes([rec[8], rec[9]]);

                assert!(
                    advance > 0,
                    "face={face} slot={slot} must have positive advance"
                );
                if slot == 0 {
                    // Space character (' ', 0x20) has empty bitmap and positive advance.
                    assert_eq!((w, h), (0, 0), "space glyph should have empty bitmap");
                } else {
                    assert!(
                        w > 0 && h > 0,
                        "face={face} slot={slot} must have non-empty glyph bounds"
                    );
                    assert!(
                        x + w <= ATLAS_W && y + h <= ATLAS_H,
                        "face={face} slot={slot} bounds ({x},{y},{w},{h}) out of atlas"
                    );
                    // Verify at least one non-zero alpha pixel exists in the baked atlas rect.
                    let mut nonzero_alpha = false;
                    for py in y..y + h {
                        for px in x..x + w {
                            if ATLAS[(py * ATLAS_W + px) * 4 + 3] > 0 {
                                nonzero_alpha = true;
                                break;
                            }
                        }
                        if nonzero_alpha {
                            break;
                        }
                    }
                    assert!(
                        nonzero_alpha,
                        "face={face} slot={slot} rendered blank pixels in atlas"
                    );
                }
            }
        }
    }
}
