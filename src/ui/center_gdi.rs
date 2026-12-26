//! GDI primitives shared by the settings and plugin pages.
use super::*;

pub(super) struct MFonts {
    pub(super) big: HFONT,
    pub(super) name: HFONT,
    pub(super) body: HFONT,
    pub(super) small: HFONT,
    pub(super) head: HFONT,
    pub(super) glyph: HFONT,
    pub(super) big_glyph: HFONT,
}

impl MFonts {
    pub(super) fn new(scale: f32) -> Self {
        let make = |px: f32, weight: i32, face: PCWSTR| unsafe {
            CreateFontW(
                -(px * scale).round() as i32,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                face,
            )
        };
        let ui = w!("Segoe UI");
        let glyph = make(18.0, 400, w!("Segoe Fluent Icons"));
        let fluent = unsafe {
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, glyph.into());
            let mut face = [0u16; 64];
            let _ = GetTextFaceW(dc, Some(&mut face));
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            face.starts_with(&"Segoe Fluent Icons".encode_utf16().collect::<Vec<_>>())
        };
        let icons = if fluent {
            w!("Segoe Fluent Icons")
        } else {
            w!("Segoe MDL2 Assets")
        };
        Self {
            big: make(22.0, 600, ui),
            name: make(14.0, 400, ui),
            body: make(13.5, 400, ui),
            small: make(12.0, 400, ui),
            head: make(12.0, 600, ui),
            glyph: if fluent {
                glyph
            } else {
                unsafe {
                    let _ = DeleteObject(glyph.into());
                }
                make(18.0, 400, icons)
            },
            big_glyph: make(26.0, 400, icons),
        }
    }
}

impl Drop for MFonts {
    fn drop(&mut self) {
        for f in [
            self.big,
            self.name,
            self.body,
            self.small,
            self.head,
            self.glyph,
            self.big_glyph,
        ] {
            unsafe {
                let _ = DeleteObject(f.into());
            }
        }
    }
}

// Only the four corners need alpha. Keep a small, bounded cache on the
// settings thread, independent of the window dimensions.
struct Corners {
    diameter: i32,
    color: u32,
    bitmap: HBITMAP,
}

impl Drop for Corners {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

thread_local! {
    static CORNERS: RefCell<Vec<Corners>> = const { RefCell::new(Vec::new()) };
}

// Subpixel coverage on an 8x8 grid, in sixteenths of a pixel.
fn coverage(x: i32, y: i32, d: i32) -> u32 {
    let radius = d * 8;
    let mut count = 0;
    for j in 0..8 {
        let dy = 16 * y + 2 * j + 1 - radius;
        for i in 0..8 {
            let dx = 16 * x + 2 * i + 1 - radius;
            count += u32::from(dx * dx + dy * dy <= radius * radius);
        }
    }
    (count * 255 + 32) / 64
}

impl Corners {
    fn new(diameter: i32, color: u32) -> Option<Self> {
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = diameter;
        info.bmiHeader.biHeight = -diameter;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = std::ptr::null_mut();
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let n = diameter as usize;
            let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), n * n);
            for y in 0..n.div_ceil(2) {
                for x in 0..n.div_ceil(2) {
                    let a = coverage(x as i32, y as i32, diameter);
                    // COLORREF is BGR; the DIB needs premultiplied ARGB.
                    let ch = |shift: u32| (((color >> shift) & 255) * a + 127) / 255;
                    let pixel = (a << 24) | (ch(0) << 16) | (ch(8) << 8) | ch(16);
                    for row in [y, n - 1 - y] {
                        pixels[row * n + x] = pixel;
                        pixels[row * n + n - 1 - x] = pixel;
                    }
                }
            }
            Some(Self {
                diameter,
                color,
                bitmap,
            })
        }
    }
}

pub(super) unsafe fn fill(hdc: HDC, r: RECT, color: u32, diameter: i32) {
    let w = r.right - r.left;
    let h = r.bottom - r.top;
    if w <= 0 || h <= 0 {
        return;
    }
    let d = diameter.min(w).min(h).min(128);
    unsafe {
        let brush = GetStockObject(DC_BRUSH);
        let old_color = SetDCBrushColor(hdc, COLORREF(color));
        let solid = |area: RECT| {
            FillRect(hdc, &area, HBRUSH(brush.0));
        };
        let drawn = d >= 2
            && CORNERS.with(|cache| {
                let mut cache = cache.borrow_mut();
                let tile = if let Some(tile) =
                    cache.iter().find(|t| t.diameter == d && t.color == color)
                {
                    tile
                } else {
                    let Some(tile) = Corners::new(d, color) else {
                        return false;
                    };
                    if cache.len() >= 32 {
                        cache.remove(0);
                    }
                    cache.push(tile);
                    cache.last().unwrap()
                };
                let src = CreateCompatibleDC(Some(hdc));
                if src.0.is_null() {
                    return false;
                }
                let old = SelectObject(src, tile.bitmap.into());
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let k = d / 2;
                if w > 2 * k {
                    solid(RECT {
                        left: r.left + k,
                        right: r.right - k,
                        ..r
                    });
                }
                for (x, sx) in [(r.left, 0), (r.right - k, d - k)] {
                    if h > 2 * k {
                        solid(RECT {
                            left: x,
                            top: r.top + k,
                            right: x + k,
                            bottom: r.bottom - k,
                        });
                    }
                    for (y, sy) in [(r.top, 0), (r.bottom - k, d - k)] {
                        let _ = AlphaBlend(hdc, x, y, k, k, src, sx, sy, k, k, blend);
                    }
                }
                SelectObject(src, old);
                let _ = DeleteDC(src);
                true
            });
        if !drawn {
            solid(r);
        }
        SetDCBrushColor(hdc, old_color);
    }
}

#[test]
fn circle_has_symmetric_antialiased_edges() {
    for d in [15, 16, 20, 22, 28, 33] {
        assert_eq!(coverage(0, 0, d), 0);
        assert_eq!(coverage(d / 2, d / 2, d), 255);
        assert!((0..d).any(|x| (1..255).contains(&coverage(x, 0, d))));
        for x in 0..d {
            assert_eq!(coverage(x, 1, d), coverage(d - 1 - x, d - 2, d));
        }
    }
}

/// Draws text; returns its height.
pub(super) unsafe fn text(
    hdc: HDC,
    font: HFONT,
    color: u32,
    s: &str,
    mut r: RECT,
    flags: DRAW_TEXT_FORMAT,
) -> i32 {
    // An empty slice has a dangling pointer, which DrawTextW reads: nothing to draw anyway.
    if s.is_empty() {
        return 0;
    }
    unsafe {
        let mut w: Vec<u16> = s.encode_utf16().collect();
        SelectObject(hdc, font.into());
        SetTextColor(hdc, COLORREF(color));
        DrawTextW(hdc, &mut w, &mut r, flags | DT_NOPREFIX)
    }
}
