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
pub const BUTTON_L: u32 = 2048;
pub const BUTTON_R: u32 = 4096;
pub const BUTTON_X: u32 = 8192;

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

    fn advance_ui(text: &str, px: f32) -> f32 {
        let scale = px / 36.0;
        text.chars()
            .filter_map(|c| {
                let slot = match c {
                    ' '..='~' => (c as u32 - 32) as usize,
                    '\u{2022}' => 95,
                    '\u{25c0}' => 96,
                    '\u{25b6}' => 97,
                    '\u{25b2}' => 98,
                    '\u{25bc}' => 99,
                    '\u{2192}' => 100,
                    _ => (b'?' - 32) as usize,
                };
                let offset = slot * 10;
                let rec = GLYPHS.get(offset..offset + 10)?;
                Some(f32::from(u16::from_be_bytes([rec[8], rec[9]])) / 64.0)
            })
            .sum::<f32>()
            * scale
    }

    #[test]
    fn text_buffers_and_ui_budgets_fit_versioned_strings() {
        use crate::local_wire::{LocalMenu, LocalRow, Text};

        let engine_name = "Minecraft 26.10.2 Engine v1.12.4";
        let engine_pill = "< Minecraft 26.10.2 Engine v1.12.4 >";
        let progress_title = "Updating Horizon Night to v1.10.4";
        let update_modal_line = "Update Minecraft 26.4.1 Engine (v1.0.2 -> v1.0.3)";

        assert_eq!(Text::<96>::new(engine_name).as_str(), engine_name);
        assert_eq!(Text::<64>::new(engine_pill).as_str(), engine_pill);
        assert_eq!(Text::<96>::new(progress_title).as_str(), progress_title);
        assert_eq!(Text::<96>::new(update_modal_line).as_str(), update_modal_line);

        let mut menu = LocalMenu::default();
        menu.title = Text::new(progress_title);
        menu.engine_pill = Text::new(engine_pill);
        menu.play_detail = Text::new(engine_name);
        menu.rows[0] = LocalRow {
            label: Text::new(engine_name),
            detail: Text::new(update_modal_line),
            state: 0,
        };
        assert_eq!(menu.title.as_str(), progress_title);
        assert_eq!(menu.engine_pill.as_str(), engine_pill);
        assert_eq!(menu.play_detail.as_str(), engine_name);
        assert_eq!(menu.rows[0].label.as_str(), engine_name);
        assert_eq!(menu.rows[0].detail.as_str(), update_modal_line);

        // TV Home dock Version Pill inner width = 400 - 23 - 18 = 359 px
        let tv_pill_max_w = 400.0 - 23.0 - 18.0;
        let pill_px = (tv_pill_max_w / advance_ui(engine_pill, 1.0).max(1.0)).min(31.0);
        assert!(
            pill_px >= 16.0,
            "TV pill font size too small for '{engine_pill}': {pill_px}"
        );

        // GamePad Home dock Version Pill inner width = 560 - 23 - 18 = 519 px
        let drc_pill_max_w = 560.0 - 23.0 - 18.0;
        let drc_pill_px = (drc_pill_max_w / advance_ui(engine_pill, 1.0).max(1.0)).min(31.0);
        assert!(
            drc_pill_px >= 22.0,
            "GamePad pill font size too small for '{engine_pill}': {drc_pill_px}"
        );

        // Progress title on TV (max_w = 1280 - 144 = 1136 px)
        let title_px = (1136.0 / advance_ui(progress_title, 1.0).max(1.0)).min(69.0);
        assert!(
            title_px >= 32.0,
            "Progress title font size too small for '{progress_title}': {title_px}"
        );

        // Update modal header (max_w = 1000 - 56 = 944 px)
        let modal_px = (944.0 / advance_ui(update_modal_line, 1.0).max(1.0)).min(42.0);
        assert!(
            modal_px >= 28.0,
            "Update modal header font size too small for '{update_modal_line}': {modal_px}"
        );
    }
}
