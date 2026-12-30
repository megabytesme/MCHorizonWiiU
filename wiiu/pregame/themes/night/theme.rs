use crate::canvas::{Atlas, Canvas, Color, Display, Point, Rect};
use crate::launcher::{Action, ActionState, Page, Row, View};
use crate::session::SessionStatus;

const ATLAS_WIDTH: u32 = 512;
const ATLAS_HEIGHT: u32 = 512;
const TEX_W: f32 = 1024.0;
const TEX_H: f32 = 1024.0;
const GLYPHS_PER_FACE: usize = 101;
pub const ATLAS: Atlas = Atlas {
    width: ATLAS_WIDTH,
    height: ATLAS_HEIGHT,
    pixels: include_bytes!("night-atlas.rgba"),
    white: [309.5 / TEX_W, 0.5 / TEX_H],
};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct MediaOverlay {
    pub icon_mask: u8,
    pub is_detail: u8,
    pub shot_count: u8,
    pub shot_base: u8,
    pub shot_mask: u16,
    pub _pad: u16,
}

#[derive(Clone, Copy, Default)]
pub struct PaintMetrics {
    pub max_scroll: f32,
    pub body_box: Option<Rect>,
}
const GLYPHS: &[u8] = include_bytes!("night-fonts.bin");

const PAGE: Color = Color::rgb(0x0e0b26);
const INK: Color = Color::rgb(0xf4f2ff);
const SOFT: Color = Color::rgb(0xcfc9ea);
const MUTED: Color = Color::rgb(0xa59fc6);
const ACCENT: Color = Color::rgb(0x7656fa);
const FOCUS: Color = Color::rgb(0xa08cff);
const DANGER: Color = Color::rgb(0xff8a78);
const RULE: Color = Color::rgba(185, 172, 255, 30);
const PLATE: Color = Color::rgba(21, 17, 46, 225);
const RAISED: Color = Color::rgb(0x231c4a);
const WHITE: Color = Color::rgb(0xffffff);

fn art(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x / TEX_W, y / TEX_H, w / TEX_W, h / TEX_H)
}

#[derive(Clone, Copy)]
enum Font {
    Ui,
    Display,
    Mono,
}

impl Font {
    fn source_px(self) -> f32 {
        match self {
            Self::Ui => 36.0,
            Self::Display => 48.0,
            Self::Mono => 25.0,
        }
    }

    fn glyph_slot(self, slot: usize) -> Option<Glyph> {
        if slot >= GLYPHS_PER_FACE {
            return None;
        }
        let offset = (self as usize * GLYPHS_PER_FACE + slot) * 10;
        let [x_hi, x_lo, y_hi, y_lo, w, h, left, top, advance_hi, advance_lo] =
            *GLYPHS.get(offset..offset + 10)?
        else {
            return None;
        };
        Some(Glyph {
            x: f32::from(u16::from_be_bytes([x_hi, x_lo])),
            y: f32::from(u16::from_be_bytes([y_hi, y_lo])),
            w: f32::from(w),
            h: f32::from(h),
            left: f32::from(left as i8),
            top: f32::from(top as i8),
            advance: f32::from(u16::from_be_bytes([advance_hi, advance_lo])) / 64.0,
        })
    }

    fn advance(self, text: &str, px: f32) -> f32 {
        let scale = px / self.source_px();
        text.chars()
            .filter_map(|character| self.glyph_slot(char_to_glyph_slot(character)))
            .map(|glyph| glyph.advance)
            .sum::<f32>()
            * scale
    }

    fn draw(self, canvas: &mut Canvas<'_>, position: [f32; 2], px: f32, color: Color, text: &str) {
        self.draw_slots(
            canvas,
            position,
            px,
            color,
            text.chars().map(char_to_glyph_slot),
        );
    }

    fn draw_bytes(
        self,
        canvas: &mut Canvas<'_>,
        position: [f32; 2],
        px: f32,
        color: Color,
        text: &[u8],
    ) {
        self.draw_slots(
            canvas,
            position,
            px,
            color,
            text.iter().map(|&b| char_to_glyph_slot(b as char)),
        );
    }

    fn draw_slots(
        self,
        canvas: &mut Canvas<'_>,
        [mut x, baseline]: [f32; 2],
        px: f32,
        color: Color,
        slots: impl Iterator<Item = usize>,
    ) {
        let scale = px / self.source_px();
        for glyph in slots.filter_map(|slot| self.glyph_slot(slot)) {
            if glyph.w > 0.0 && glyph.h > 0.0 {
                canvas.texture(
                    Rect::new(
                        x + glyph.left * scale,
                        baseline + glyph.top * scale,
                        glyph.w * scale,
                        glyph.h * scale,
                    ),
                    art(glyph.x, glyph.y, glyph.w, glyph.h),
                    color,
                );
            }
            x += glyph.advance * scale;
        }
    }

    fn right(self, canvas: &mut Canvas<'_>, [x, y]: [f32; 2], px: f32, color: Color, text: &str) {
        self.draw(canvas, [x - self.advance(text, px), y], px, color, text);
    }

    fn draw_ellipsized(
        self,
        canvas: &mut Canvas<'_>,
        position: [f32; 2],
        px: f32,
        color: Color,
        text: &str,
        max_px: f32,
    ) {
        let mut buf = [0u8; 256];
        let fitted = fit_or_ellipsize(text, self, px, max_px, &mut buf);
        self.draw(canvas, position, px, color, fitted);
    }

    fn right_ellipsized(
        self,
        canvas: &mut Canvas<'_>,
        [x, y]: [f32; 2],
        px: f32,
        color: Color,
        text: &str,
        max_px: f32,
    ) {
        let mut buf = [0u8; 256];
        let fitted = fit_or_ellipsize(text, self, px, max_px, &mut buf);
        self.right(canvas, [x, y], px, color, fitted);
    }
}

fn fit_or_ellipsize<'a>(
    text: &'a str,
    font: Font,
    px: f32,
    max_px: f32,
    buf: &'a mut [u8],
) -> &'a str {
    if max_px <= 0.0 || text.is_empty() {
        return "";
    }
    if font.advance(text, px) <= max_px {
        return text;
    }
    const ELLIPSIS: &str = "...";
    let ellipsis_w = font.advance(ELLIPSIS, px);
    if ellipsis_w >= max_px || buf.len() < ELLIPSIS.len() {
        return "";
    }
    let avail_w = max_px - ellipsis_w;
    let max_copy = buf.len() - ELLIPSIS.len();
    let mut best = 0usize;
    for (idx, ch) in text.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_copy {
            break;
        }
        if font.advance(&text[..next], px) <= avail_w {
            best = next;
        } else {
            break;
        }
    }
    buf[..best].copy_from_slice(&text.as_bytes()[..best]);
    buf[best..best + ELLIPSIS.len()].copy_from_slice(ELLIPSIS.as_bytes());
    core::str::from_utf8(&buf[..best + ELLIPSIS.len()]).unwrap_or(ELLIPSIS)
}

fn char_to_glyph_slot(character: char) -> usize {
    match character {
        ' '..='~' => (character as u32 - 32) as usize,
        '\u{2022}' => 95, // •
        '\u{25c0}' => 96, // ◀
        '\u{25b6}' => 97, // ▶
        '\u{25b2}' => 98, // ▲
        '\u{25bc}' => 99, // ▼
        '\u{2192}' => 100, // →
        _ => (b'?' - 32) as usize,
    }
}

struct Glyph {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    left: f32,
    top: f32,
    advance: f32,
}

#[derive(Clone, Copy)]
struct Layout {
    display: Display,
    inset: f32,
    right: f32,
}

impl Layout {
    fn for_display(display: Display) -> Self {
        let inset = if display == Display::GamePad {
            48.0
        } else {
            72.0
        };
        Self {
            display,
            inset,
            right: 1280.0 - inset,
        }
    }

    fn width(self) -> f32 {
        self.right - self.inset
    }

    fn home_rows(self) -> Rect {
        match self.display {
            Display::Tv => Rect::new(754.0, 161.0, 454.0, 360.0),
            Display::GamePad => Rect::new(self.inset, 319.0, self.width(), 310.0),
        }
    }

    fn inner_rows(self, count: usize) -> Rect {
        let (y, width, step) = match self.display {
            Display::Tv => (283.0, 720.0, 70.0),
            Display::GamePad => (249.0, self.width(), 81.0),
        };
        Rect::new(self.inset, y, width, step * count as f32)
    }

    fn row_rect(self, view: View, index: usize) -> Rect {
        match view.page {
            Page::Home if view.local.is_some() && index == 0 => {
                // Engine Version Pill immediately to the left of [A] PLAY on Home dock.
                if self.display == Display::Tv {
                    Rect::new(self.inset, 294.0, 400.0, 76.0)
                } else {
                    Rect::new(self.inset, 215.0, 560.0, 76.0)
                }
            }
            Page::Home if view.local.is_some() && index == 1 => {
                // Primary contextual CTA ([A] PLAY / Download Engine / Prepare Assets) right of Pill.
                if self.display == Display::Tv {
                    Rect::new(self.inset + 414.0, 294.0, 248.0, 76.0)
                } else {
                    Rect::new(self.inset + 580.0, 215.0, 340.0, 76.0)
                }
            }
            Page::Home if view.local.is_some() => {
                let group = self.home_rows();
                let list_count = view.rows().len().saturating_sub(2).max(1);
                let step = group.h / list_count as f32;
                Rect::new(
                    group.x + 10.0,
                    group.y + (index.saturating_sub(2) as f32) * step + 5.0,
                    group.w - 20.0,
                    step - 10.0,
                )
            }
            Page::Home if index == 0 => {
                let y = if self.display == Display::Tv {
                    294.0
                } else {
                    215.0
                };
                Rect::new(self.inset, y, 340.0, 76.0)
            }
            Page::Home => {
                let group = self.home_rows();
                let step = group.h / (view.rows().len() - 1) as f32;
                Rect::new(
                    group.x + 10.0,
                    group.y + (index.saturating_sub(1) as f32) * step + 5.0,
                    group.w - 20.0,
                    step - 10.0,
                )
            }
            Page::Loading | Page::Session | Page::Error => {
                let y = match (self.display, view.page) {
                    (Display::Tv, Page::Loading) => 407.0,
                    (Display::GamePad, Page::Loading) => 364.0,
                    (Display::Tv, _) => 284.0,
                    (Display::GamePad, _) => 243.0,
                };
                Rect::new(self.inset, y, 355.0, 74.0)
            }
            Page::Local => {
                if let Some(local) = view.local {
                    if local.modal != 0 {
                        // Centered Update Available modal: side-by-side primary/secondary buttons at bottom.
                        let modal_x = 140.0;
                        let modal_w = 1000.0;
                        let btn_w = (modal_w - 72.0) / 2.0;
                        let btn_y = 532.0;
                        let col = (index % 2) as f32;
                        return Rect::new(
                            modal_x + 24.0 + col * (btn_w + 24.0),
                            btn_y,
                            btn_w,
                            64.0,
                        );
                    }
                    if !local.body.as_str().is_empty() {
                        // Page with scrollable wrapped body + gallery card above action rows (e.g. Mod Detail).
                        let y = 500.0;
                        let step = 58.0;
                        return Rect::new(
                            self.inset + 10.0,
                            y + index as f32 * step + 4.0,
                            self.width() - 20.0,
                            step - 8.0,
                        );
                    }
                }
                let y = if self.display == Display::Tv {
                    266.0
                } else {
                    233.0
                };
                let step = if self.display == Display::Tv {
                    62.0
                } else {
                    67.0
                };
                Rect::new(
                    self.inset + 10.0,
                    y + index as f32 * step + 4.0,
                    self.width() - 20.0,
                    step - 8.0,
                )
            }
            _ => {
                let count = view.rows().len().max(1);
                let group = self.inner_rows(count);
                let step = group.h / count as f32;
                Rect::new(
                    group.x + 10.0,
                    group.y + index as f32 * step + 5.0,
                    group.w - 20.0,
                    step - 10.0,
                )
            }
        }
    }
}

pub fn hit_test(view: View, point: Point) -> Option<Action> {
    let layout = Layout::for_display(Display::GamePad);
    view.rows().enumerate().find_map(|(index, row)| {
        (row.state != ActionState::Disabled && layout.row_rect(view, index).contains(point))
            .then_some(row.action)
    })
}

fn rounded(canvas: &mut Canvas<'_>, rect: Rect, radius: f32, color: Color) {
    let Rect { x, y, w, h } = rect;
    let right = x + w - radius;
    let bottom = y + h - radius;
    let middle = w - radius * 2.0;
    canvas.solid(Rect::new(x + radius, y, middle, radius), color);
    canvas.solid(Rect::new(x, y + radius, w, h - 2.0 * radius), color);
    canvas.solid(Rect::new(x + radius, bottom, middle, radius), color);
    for (x, y, u, v, du, dv) in [
        (x, y, 312.0, 0.0, 16.0, 16.0),
        (right, y, 328.0, 0.0, -16.0, 16.0),
        (x, bottom, 312.0, 16.0, 16.0, -16.0),
        (right, bottom, 328.0, 16.0, -16.0, -16.0),
    ] {
        canvas.texture(Rect::new(x, y, radius, radius), art(u, v, du, dv), color);
    }
}

fn header(canvas: &mut Canvas<'_>, view: View, layout: Layout, media: MediaOverlay) {
    let x = layout.inset;
    canvas.texture(
        Rect::new(x, 39.0, 42.0, 42.0),
        art(264.0, 0.0, 40.0, 40.0),
        WHITE,
    );
    Font::Display.draw(canvas, [x + 54.0, 71.0], 33.0, INK, "Horizon");
    Font::Mono.right(canvas, [layout.right, 69.0], 21.0, SOFT, "Wii U");
    canvas.solid(Rect::new(x, 101.0, layout.width(), 1.0), RULE);

    let baseline = if layout.display == Display::Tv {
        178.0
    } else {
        156.0
    };
    let detail_icon = media.is_detail != 0 && (media.icon_mask & 1) != 0;
    let detail_shot = media.is_detail != 0 && media.shot_count > 0 && (media.shot_mask & 1) != 0 && media.shot_base == 0;
    if detail_icon {
        let icon_rect = Rect::new(x, baseline - 48.0, 64.0, 64.0);
        rounded(canvas, Rect::new(icon_rect.x - 2.0, icon_rect.y - 2.0, 68.0, 68.0), 8.0, FOCUS);
        canvas.texture(icon_rect, art(512.0, 0.0, 64.0, 64.0), WHITE);
    }
    let title_x = if view.page == Page::Error {
        rounded(
            canvas,
            Rect::new(x, baseline - 32.0, 13.0, 13.0),
            6.0,
            DANGER,
        );
        x + 28.0
    } else if detail_icon {
        x + 78.0
    } else {
        x
    };
    let max_text_w = if detail_shot {
        (layout.width() - 210.0).max(320.0)
    } else if view.page == Page::Home && layout.display == Display::Tv {
        (layout.home_rows().x - x - 20.0).max(320.0)
    } else {
        layout.width()
    };
    let size: f32 = if layout.display == Display::Tv {
        64.0
    } else {
        58.0
    };
    let font = match view.session {
        _ if view.page == Page::Local => Font::Ui,
        Some(SessionStatus::Saving | SessionStatus::SaveFailed(_) | SessionStatus::Stopping(_)) => {
            Font::Ui
        }
        _ => Font::Display,
    };
    let title_max_w = (max_text_w - (title_x - x)).max(200.0);
    let fitted_size = size.min(title_max_w / Font::Ui.advance(view.title(), 1.0).max(1.0));
    font.draw(canvas, [title_x, baseline], fitted_size, INK, view.title());
    let desc_px: f32 = if layout.display == Display::Tv {
        26.0
    } else {
        25.0
    };
    Font::Ui.draw(
        canvas,
        [x, baseline + 36.0],
        desc_px.min(max_text_w / Font::Ui.advance(view.description(), 1.0).max(1.0)),
        SOFT,
        view.description(),
    );

    if detail_shot {
        let (shot_w, shot_h, shot_y) = (176.0, 99.0, 108.0);
        let shot_x = layout.right - shot_w;
        rounded(canvas, Rect::new(shot_x - 2.0, shot_y - 2.0, shot_w + 4.0, shot_h + 4.0), 8.0, FOCUS);
        canvas.texture(Rect::new(shot_x, shot_y, shot_w, shot_h), art(512.0, 64.0, 256.0, 144.0), WHITE);
    }

    if view.page == Page::Versions {
        Font::Mono.right(
            canvas,
            [layout.right, baseline - 3.0],
            22.0,
            INK,
            env!("CARGO_PKG_VERSION"),
        );
        Font::Ui.right(
            canvas,
            [layout.right, baseline + 27.0],
            21.0,
            MUTED,
            "Launcher version",
        );
    }
}

fn button(canvas: &mut Canvas<'_>, rect: Rect, row: Row<'_>, focused: bool) {
    let enabled = row.state != ActionState::Disabled;
    let primary = enabled && matches!(row.action, Action::Play | Action::SaveAndQuit);
    let fill = if primary { ACCENT } else { RAISED };
    if focused {
        rounded(canvas, rect, 17.0, FOCUS);
        rounded(
            canvas,
            Rect::new(rect.x + 3.0, rect.y + 3.0, rect.w - 6.0, rect.h - 6.0),
            14.0,
            fill,
        );
    } else {
        rounded(canvas, rect, 17.0, fill);
    }
    if row.action == Action::Play {
        icon_triangle(canvas, rect.x + 26.0, rect.y + 25.0);
    }
    let offset = if row.action == Action::Play {
        60.0
    } else {
        23.0
    };
    let max_w = (rect.w - offset - 18.0).max(40.0);
    let fitted_px = (max_w / Font::Ui.advance(row.label, 1.0).max(1.0)).min(31.0);
    let draw_px = fitted_px.max(16.0);
    Font::Ui.draw_ellipsized(
        canvas,
        [rect.x + offset, rect.y + rect.h / 2.0 + draw_px * 0.32],
        draw_px,
        if enabled { INK } else { MUTED },
        row.label,
        max_w,
    );
}

fn icon_triangle(canvas: &mut Canvas<'_>, x: f32, y: f32) {
    // Aligned with the Night sky's pixel grid.
    for (index, height) in [25.0, 19.0, 13.0, 7.0].into_iter().enumerate() {
        canvas.solid(
            Rect::new(
                x + index as f32 * 4.5,
                y + (25.0 - height) / 2.0,
                4.5,
                height,
            ),
            INK,
        );
    }
}

fn list_row(canvas: &mut Canvas<'_>, rect: Rect, row: Row<'_>, focused: bool, icon_slot: Option<u32>) {
    let selected = row.state == ActionState::Selected;
    if focused {
        rounded(canvas, rect, 11.0, FOCUS);
        rounded(
            canvas,
            Rect::new(rect.x + 2.0, rect.y + 2.0, rect.w - 4.0, rect.h - 4.0),
            9.0,
            RAISED,
        );
    } else if selected {
        rounded(canvas, rect, 11.0, RAISED);
    }

    let disabled = row.state == ActionState::Disabled;
    let label = if disabled { MUTED } else { INK };
    let baseline = rect.y + rect.h / 2.0 + 10.0;
    let marker_x = rect.x + rect.w - 32.0;
    let icon_indent = if let Some(slot) = icon_slot {
        let icon_sz = (rect.h - 10.0).clamp(28.0, 44.0);
        let ix = rect.x + 12.0;
        let iy = rect.y + (rect.h - icon_sz) / 2.0;
        canvas.texture(
            Rect::new(ix, iy, icon_sz, icon_sz),
            art(512.0 + (slot as f32) * 64.0, 0.0, 64.0, 64.0),
            WHITE,
        );
        icon_sz + 14.0
    } else {
        0.0
    };
    let detail_width = Font::Mono.advance(row.detail, 21.0).min(rect.w * 0.48);
    let label_width = (rect.w - detail_width - 72.0 - icon_indent).max(80.0);
    let label_size = (label_width / Font::Ui.advance(row.label, 1.0).max(1.0))
        .min(29.0)
        .max(16.0);
    Font::Ui.draw_ellipsized(
        canvas,
        [rect.x + 17.0 + icon_indent, baseline],
        label_size,
        label,
        row.label,
        label_width,
    );

    let detail_right = if selected {
        marker_x - 9.0
    } else {
        rect.x + rect.w - 17.0
    };
    let detail_size = (detail_width / Font::Mono.advance(row.detail, 1.0).max(1.0))
        .min(21.0)
        .max(13.0);
    Font::Mono.right_ellipsized(
        canvas,
        [detail_right, baseline - 2.0],
        detail_size,
        SOFT,
        row.detail,
        detail_width,
    );
    if selected {
        // An ink-colored check identifies the saved selection even when
        // controller focus is on a different row.
        canvas.solid(Rect::new(marker_x + 1.0, baseline - 6.0, 3.0, 5.0), INK);
        canvas.solid(Rect::new(marker_x + 4.0, baseline - 3.0, 3.0, 5.0), INK);
        canvas.solid(Rect::new(marker_x + 7.0, baseline - 7.0, 3.0, 7.0), INK);
        canvas.solid(Rect::new(marker_x + 10.0, baseline - 10.0, 3.0, 5.0), INK);
    }
}

fn loading(canvas: &mut Canvas<'_>, view: View, layout: Layout, frame: u32) {
    let (y, w) = match layout.display {
        Display::Tv => (312.0, 621.0),
        Display::GamePad => (267.0, layout.width()),
    };
    let x = layout.inset;
    rounded(canvas, Rect::new(x, y, w, 58.0), 15.0, PLATE);
    let track = w - 126.0;
    canvas.solid(Rect::new(x + 20.0, y + 27.0, track, 5.0), RULE);
    let Some(progress) = view.progress() else {
        let span = track * 0.22;
        let position = (frame % 80) as f32 / 80.0;
        canvas.solid(
            Rect::new(x + 20.0 + (track - span) * position, y + 27.0, span, 5.0),
            ACCENT,
        );
        return;
    };
    canvas.solid(
        Rect::new(x + 20.0, y + 27.0, track * f32::from(progress) / 100.0, 5.0),
        ACCENT,
    );
    let digits = [
        b'0' + progress / 100,
        b'0' + progress / 10 % 10,
        b'0' + progress % 10,
        b'%',
    ];
    let shown = if progress >= 100 {
        digits.as_slice()
    } else if progress >= 10 {
        &digits[1..]
    } else {
        &digits[2..]
    };
    Font::Mono.draw_bytes(canvas, [x + w - 87.0, y + 38.0], 26.0, INK, shown);
}

/// Streams wrapped lines for unlimited-length text without any fixed line/character ceiling.
fn for_each_wrapped_line(text: &str, px: f32, text_w: f32, mut f: impl FnMut(usize, &str)) {
    let mut line_idx = 0usize;
    for para in text.split('\n') {
        if para.trim().is_empty() {
            f(line_idx, "");
            line_idx += 1;
            continue;
        }
        let bytes = para.as_bytes();
        let mut start = 0usize;
        while start < bytes.len() {
            while start < bytes.len() && bytes[start] == b' ' {
                start += 1;
            }
            if start >= bytes.len() {
                break;
            }
            let mut end = start;
            let mut last_space = start;
            while end < bytes.len() {
                let mut next = end + 1;
                while next < bytes.len() && !para.is_char_boundary(next) {
                    next += 1;
                }
                if bytes[end] == b' ' {
                    last_space = end;
                }
                if Font::Ui.advance(&para[start..next], px) > text_w {
                    if last_space > start {
                        end = last_space;
                    }
                    break;
                }
                end = next;
            }
            if end == start {
                end = start + 1;
                while end < bytes.len() && !para.is_char_boundary(end) {
                    end += 1;
                }
            }
            f(line_idx, &para[start..end]);
            line_idx += 1;
            start = end;
        }
    }
}

/// Unlimited-length word-wrapped scrollable container with optional inline multi-screenshot
/// gallery (2-up grid, UV-clipped to `rect`) and interactive scrollbar track/thumb.
/// Returns the computed `max_scroll` in logical pixels.
fn draw_wrapped_scrollable(
    canvas: &mut Canvas<'_>,
    rect: Rect,
    px: f32,
    line_h: f32,
    color: Color,
    text: &str,
    scroll_y: i32,
    media: Option<MediaOverlay>,
) -> f32 {
    let text_w = (rect.w - 30.0).max(80.0);
    let mut line_count = 0usize;
    for_each_wrapped_line(text, px, text_w, |_, _| {
        line_count += 1;
    });

    let text_h = (line_count as f32) * line_h;
    let shot_count = media
        .filter(|m| m.is_detail != 0)
        .map_or(0usize, |m| usize::from(m.shot_count));

    // Inline 2-column 16:9 screenshot gallery right below the full wrapped description.
    let gap = 14.0;
    let cols = 2usize;
    let img_w = ((text_w - gap) / cols as f32).min(460.0).max(160.0);
    let img_h = img_w * (9.0 / 16.0);
    let caption_h = 22.0;
    let gallery_header_h = if shot_count > 0 { 36.0 } else { 0.0 };
    let shot_rows = if shot_count > 0 {
        (shot_count + cols - 1) / cols
    } else {
        0
    };
    let gallery_h = if shot_count > 0 {
        gallery_header_h + (shot_rows as f32) * (img_h + caption_h + gap)
    } else {
        0.0
    };

    let content_h = text_h + gallery_h + 12.0;
    let max_scroll = (content_h - rect.h).max(0.0);
    let clamped_scroll = (scroll_y as f32).max(0.0).min(max_scroll);
    let top_y = rect.y + px;

    // Pass 2: draw only lines visible within `rect`.
    for_each_wrapped_line(text, px, text_w, |i, seg| {
        let baseline = top_y + (i as f32) * line_h - clamped_scroll;
        if baseline - px < rect.y - 2.0 || baseline > rect.y + rect.h + 2.0 {
            return;
        }
        if !seg.is_empty() {
            Font::Ui.draw(canvas, [rect.x + 8.0, baseline], px, color, seg);
        }
    });

    // Draw all mod screenshots inline inside the scrollable container with UV clipping.
    if let Some(m) = media.filter(|m| m.is_detail != 0 && m.shot_count > 0) {
        let gallery_y0 = rect.y + text_h + 14.0 - clamped_scroll;
        let hdr_baseline = gallery_y0 + 18.0;
        if hdr_baseline - 20.0 >= rect.y && hdr_baseline <= rect.y + rect.h {
            canvas.solid_clipped(
                Rect::new(rect.x + 8.0, gallery_y0 - 4.0, text_w, 1.0),
                rect,
                RULE,
            );
            Font::Mono.draw(
                canvas,
                [rect.x + 8.0, hdr_baseline],
                18.0,
                FOCUS,
                "Mod Gallery",
            );
        }
        let grid_y0 = gallery_y0 + gallery_header_h;
        let shot_base = usize::from(m.shot_base);
        for idx in 0..shot_count {
            let row = idx / cols;
            let col = idx % cols;
            let sx = rect.x + 8.0 + (col as f32) * (img_w + gap);
            let sy = grid_y0 + (row as f32) * (img_h + caption_h + gap);
            if sy + img_h + caption_h < rect.y || sy > rect.y + rect.h {
                continue;
            }
            let img_rect = Rect::new(sx, sy, img_w, img_h);
            let border_rect = Rect::new(sx - 2.0, sy - 2.0, img_w + 4.0, img_h + 4.0);
            let in_window = idx >= shot_base && idx < shot_base + 12;
            let slot = idx.saturating_sub(shot_base);
            let ready = in_window && ((m.shot_mask & (1u16 << slot)) != 0);
            if ready {
                canvas.solid_clipped(border_rect, rect, FOCUS);
                let ax = 512.0 + ((slot % 2) as f32) * 256.0;
                let ay = 64.0 + ((slot / 2) as f32) * 144.0;
                canvas.texture_clipped(img_rect, art(ax, ay, 256.0, 144.0), rect, WHITE);
            } else {
                canvas.solid_clipped(border_rect, rect, RULE);
                canvas.solid_clipped(img_rect, rect, RAISED);
                let mid_y = sy + img_h * 0.5 + 6.0;
                if mid_y - 18.0 >= rect.y && mid_y <= rect.y + rect.h {
                    Font::Mono.draw(canvas, [sx + 14.0, mid_y], 17.0, MUTED, "Loading image...");
                }
            }
            let cap_y = sy + img_h + 16.0;
            if cap_y - 15.0 >= rect.y && cap_y <= rect.y + rect.h {
                let n = (idx + 1) as u8;
                let mut lbl = [b'I', b'm', b'a', b'g', b'e', b' ', b'0', b'0'];
                let slice = if n >= 10 {
                    lbl[6] = b'0' + (n / 10);
                    lbl[7] = b'0' + (n % 10);
                    &lbl[..]
                } else {
                    lbl[6] = b'0' + n;
                    &lbl[..7]
                };
                Font::Mono.draw_bytes(canvas, [sx + 2.0, cap_y], 15.0, MUTED, slice);
            }
        }
    }

    if max_scroll > 1.0 {
        let track_x = rect.x + rect.w - 12.0;
        let track_y = rect.y + 4.0;
        let track_h = (rect.h - 8.0).max(20.0);
        canvas.solid(Rect::new(track_x, track_y, 8.0, track_h), RULE);
        let thumb_h = (track_h * (rect.h / content_h)).max(28.0).min(track_h);
        let thumb_y = track_y + (track_h - thumb_h) * (clamped_scroll / max_scroll);
        canvas.solid(Rect::new(track_x, thumb_y, 8.0, thumb_h), FOCUS);
    }

    max_scroll
}

pub fn paint(
    canvas: &mut Canvas<'_>,
    view: View,
    display: Display,
    frame: u32,
    media: MediaOverlay,
) -> PaintMetrics {
    let mut metrics = PaintMetrics::default();
    let layout = Layout::for_display(display);
    canvas.background = PAGE;
    canvas.texture(
        Rect::new(0.0, 0.0, 1280.0, 720.0),
        art(0.0, 0.0, 256.0, 144.0),
        WHITE,
    );

    if let Some(local) = view.local {
        if view.page == Page::Local && local.modal != 0 {
            // Prominent centered Update Available Modal Dialog over Night sky.
            canvas.solid(Rect::new(0.0, 0.0, 1280.0, 720.0), Color::rgba(8, 6, 20, 205));
            let modal = Rect::new(140.0, 84.0, 1000.0, 540.0);
            rounded(canvas, Rect::new(modal.x - 3.0, modal.y - 3.0, modal.w + 6.0, modal.h + 6.0), 22.0, FOCUS);
            rounded(canvas, modal, 20.0, PLATE);
            let modal_text_w = modal.w - 56.0;
            let modal_title_px = (modal_text_w / Font::Display.advance(local.title.as_str(), 1.0).max(1.0))
                .min(42.0)
                .max(20.0);
            Font::Display.draw_ellipsized(
                canvas,
                [modal.x + 28.0, modal.y + 62.0],
                modal_title_px,
                INK,
                local.title.as_str(),
                modal_text_w,
            );
            let modal_desc_px = (modal_text_w / Font::Ui.advance(local.description.as_str(), 1.0).max(1.0))
                .min(22.0)
                .max(14.0);
            Font::Ui.draw_ellipsized(
                canvas,
                [modal.x + 28.0, modal.y + 98.0],
                modal_desc_px,
                SOFT,
                local.description.as_str(),
                modal_text_w,
            );
            canvas.solid(Rect::new(modal.x + 24.0, modal.y + 114.0, modal.w - 48.0, 1.0), RULE);

            let body_box = Rect::new(modal.x + 24.0, modal.y + 126.0, modal.w - 48.0, 304.0);
            rounded(canvas, body_box, 12.0, Color::rgba(14, 11, 34, 230));
            let inner_box = Rect::new(body_box.x + 10.0, body_box.y + 8.0, body_box.w - 16.0, body_box.h - 16.0);
            metrics.max_scroll = draw_wrapped_scrollable(
                canvas,
                inner_box,
                22.0,
                30.0,
                INK,
                local.body.as_str(),
                view.scroll_y,
                None,
            );
            metrics.body_box = Some(body_box);

            for (index, row) in view.rows().enumerate() {
                let rect = layout.row_rect(view, index);
                let focused = view.focused == Some(row.action);
                button(canvas, rect, row, focused);
            }
            canvas.solid(Rect::new(layout.inset, 653.0, layout.width(), 1.0), RULE);
            Font::Mono.draw(
                canvas,
                [layout.inset, 685.0],
                20.0,
                SOFT,
                "A Update Now   B Remind Me Later   R-Stick / Touch Scroll",
            );
            return metrics;
        }
    }

    header(canvas, view, layout, media);

    if let Some(local) = view.local {
        if view.page == Page::Local && !local.body.as_str().is_empty() {
            let body_box = Rect::new(layout.inset, 224.0, layout.width(), 264.0);
            rounded(canvas, body_box, 14.0, PLATE);
            let inner_box = Rect::new(body_box.x + 12.0, body_box.y + 10.0, body_box.w - 18.0, body_box.h - 20.0);
            metrics.max_scroll = draw_wrapped_scrollable(
                canvas,
                inner_box,
                21.0,
                28.0,
                SOFT,
                local.body.as_str(),
                view.scroll_y,
                Some(media),
            );
            metrics.body_box = Some(body_box);
        }
    }

    let count = view.rows().len();
    let group = match view.page {
        Page::Home => Some(layout.home_rows()),
        Page::Profiles | Page::Versions | Page::Settings | Page::AgentControl => {
            Some(layout.inner_rows(count))
        }
        Page::Local if count > 0 => {
            let first = layout.row_rect(view, 0);
            let last = layout.row_rect(view, count - 1);
            Some(Rect::new(
                first.x - 10.0,
                first.y - 4.0,
                first.w + 20.0,
                last.y + last.h - first.y + 8.0,
            ))
        }
        _ => None,
    };
    if let Some(group) = group {
        rounded(canvas, group, 20.0, PLATE);
    }
    if view.page == Page::Loading {
        loading(canvas, view, layout, frame);
    }
    for (index, row) in view.rows().enumerate() {
        let rect = layout.row_rect(view, index);
        let focused = view.focused == Some(row.action);
        if matches!(view.page, Page::Loading | Page::Session | Page::Error)
            || row.action == Action::Play
            || (view.page == Page::Home && view.local.is_some() && row.action == Action::Versions)
        {
            button(canvas, rect, row, focused);
            if row.action == Action::SaveAndQuit
                || (row.action == Action::Play && view.local.is_none())
            {
                let x = rect.x + rect.w + 22.0;
                let right = if view.page == Page::Home && layout.display == Display::Tv {
                    layout.home_rows().x - 20.0
                } else {
                    layout.right
                };
                let size = ((right - x) / Font::Mono.advance(row.detail, 1.0).max(1.0)).min(23.0);
                Font::Mono.draw(canvas, [x, rect.y + 46.0], size, SOFT, row.detail);
            }
        } else {
            let icon_slot = if view.page == Page::Local
                && media.is_detail == 0
                && index < 3
                && (media.icon_mask & (1u8 << index)) != 0
            {
                Some(index as u32)
            } else {
                None
            };
            list_row(canvas, rect, row, focused, icon_slot);
            if index + 1 < count {
                canvas.solid(
                    Rect::new(rect.x + 16.0, rect.y + rect.h + 4.0, rect.w - 32.0, 1.0),
                    RULE,
                );
            }
        }
    }

    canvas.solid(Rect::new(layout.inset, 653.0, layout.width(), 1.0), RULE);
    Font::Mono.draw(canvas, [layout.inset, 685.0], 20.0, SOFT, view.footer());
    metrics
}
