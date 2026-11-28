//! The drawing base: double-buffered painting into a memory bitmap, GDI fills, rounded
//! rectangles and text.
//!
//! Plain GDI, no Direct2D (ADR 0007: its device costs about 50 MB and 200 ms per process). Text is
//! GDI as well: the labels drawn here are short, the editor (RichEdit) draws its own text, and GDI
//! needs neither a DirectWrite factory nor a COM text renderer. Everything goes through `Canvas`,
//! so DirectWrite on a GDI target can replace the text path later without touching the windows.
//! GDI shapes have no anti-aliasing; rounded corners show steps at larger radii.

use std::marker::PhantomData;

use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontIndirectW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint, ExtCreatePen, FillRect,
    GetDC, GetStockObject, GetTextFaceW, GetTextMetricsW, IntersectClipRect, PolyPolygon, Polyline,
    ReleaseDC, RestoreDC, RoundRect, SaveDC, SelectObject, SetBkMode, SetPolyFillMode,
    SetTextColor, ALTERNATE, BS_SOLID, CLEARTYPE_QUALITY, DEFAULT_CHARSET, DRAW_TEXT_FORMAT,
    DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE,
    DT_VCENTER, DT_WORDBREAK, HBITMAP, HDC, HFONT, HGDIOBJ, LOGBRUSH, LOGFONTW, NULL_BRUSH,
    NULL_PEN, PAINTSTRUCT, PS_ENDCAP_ROUND, PS_GEOMETRIC, PS_INSIDEFRAME, PS_JOIN_ROUND, PS_SOLID,
    SRCCOPY, TEXTMETRICW, TRANSPARENT,
};

use super::window::Window;
use crate::theme::Color;

fn colorref(c: Color) -> COLORREF {
    COLORREF(c.colorref())
}

/// A GDI font, deleted when dropped.
pub struct Font {
    handle: HFONT,
    face: String,
}

impl Font {
    /// The first face of `faces` that is installed, at `height` (`Dpi::font_height`) and
    /// `weight` (400 regular, 600 semibold). Falls back to whatever GDI maps the first face to.
    pub fn first_installed(faces: &[&str], height: i32, weight: i32) -> Option<Font> {
        Font::first_installed_styled(faces, height, weight, false)
    }

    /// As [`Font::first_installed`], in the italic of the face when `italic`.
    pub fn first_installed_styled(
        faces: &[&str],
        height: i32,
        weight: i32,
        italic: bool,
    ) -> Option<Font> {
        for face in faces {
            let font = Font::create(face, height, weight, italic)?;
            if font.face.eq_ignore_ascii_case(face) {
                return Some(font);
            }
        }
        Font::create(faces.first()?, height, weight, italic)
    }

    fn create(face: &str, height: i32, weight: i32, italic: bool) -> Option<Font> {
        let mut logfont = LOGFONTW {
            lfHeight: height,
            lfWeight: weight,
            lfItalic: u8::from(italic),
            lfCharSet: DEFAULT_CHARSET,
            lfQuality: CLEARTYPE_QUALITY,
            ..Default::default()
        };
        // Leaves room for the terminating NUL that `Default` already put there.
        let room = logfont.lfFaceName.len() - 1;
        for (dst, src) in logfont
            .lfFaceName
            .iter_mut()
            .take(room)
            .zip(face.encode_utf16())
        {
            *dst = src;
        }
        // SAFETY: `logfont` is a filled local the call copies.
        let handle = unsafe { CreateFontIndirectW(&logfont) };
        if handle.is_invalid() {
            return None;
        }
        let face = realized_face(handle).unwrap_or_default();
        Some(Font { handle, face })
    }

    /// The face GDI actually uses for this font, for the log.
    pub fn face(&self) -> &str {
        &self.face
    }

    /// The size `text` takes in this font, in device pixels: one line, or wrapped at `wrap` pixels.
    pub fn measure(&self, text: &str, wrap: Option<i32>) -> (i32, i32) {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        let mut rect = RECT {
            right: wrap.unwrap_or(0).max(1),
            ..RECT::default()
        };
        let format = DT_CALCRECT
            | DT_NOPREFIX
            | if wrap.is_some() {
                DT_WORDBREAK
            } else {
                DT_SINGLELINE
            };
        // SAFETY: a memory DC compatible with the screen, deleted below; the font is selected out
        // again before; `units` and `rect` are locals (DT_CALCRECT only writes `rect`).
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return (0, 0);
            }
            let old = SelectObject(dc, self.handle.into());
            DrawTextW(dc, &mut units, &mut rect, format);
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
        }
        (rect.right - rect.left, rect.bottom - rect.top)
    }

    /// The font's natural line height in device pixels: `tmHeight + tmExternalLeading`.
    pub fn natural_line_height(&self) -> Option<i32> {
        // SAFETY: a memory DC compatible with the screen, deleted below; the font is selected
        // out again before; `metrics` is a local the call fills.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let old = SelectObject(dc, self.handle.into());
            let mut metrics = TEXTMETRICW::default();
            let ok = GetTextMetricsW(dc, &mut metrics).as_bool();
            SelectObject(dc, old);
            let _ = DeleteDC(dc);
            ok.then_some(metrics.tmHeight + metrics.tmExternalLeading)
        }
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: the font was created by this type and is not selected into any DC (every
        // selection in `Canvas` is undone before it returns).
        let _ = unsafe { DeleteObject(self.handle.into()) };
    }
}

/// The face name GDI maps a font to, read from a memory DC.
fn realized_face(font: HFONT) -> Option<String> {
    // SAFETY: a memory DC compatible with the screen, deleted below.
    let dc = unsafe { CreateCompatibleDC(None) };
    if dc.is_invalid() {
        return None;
    }
    let mut buf = [0u16; 64];
    // SAFETY: `font` is valid; the old object is selected back before the DC is deleted; `buf`
    // is a local whose length the call receives.
    let len = unsafe {
        let old = SelectObject(dc, font.into());
        let len = GetTextFaceW(dc, Some(&mut buf));
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        len
    };
    let len = usize::try_from(len).ok()?.min(buf.len());
    // GetTextFaceW counts the terminating NUL.
    let end = buf[..len].iter().position(|&u| u == 0).unwrap_or(len);
    String::from_utf16(&buf[..end]).ok()
}

/// How `Canvas::text` places a string in its rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextLayout {
    /// One line, vertically centered, cut with an ellipsis.
    Left,
    /// One line, centered both ways, cut with an ellipsis.
    Center,
    /// Wrapped at word boundaries from the top.
    Wrap,
    /// One line at the right end, vertically centered, cut with an ellipsis.
    Right,
}

/// Draws into the target of one paint. Coordinates are client device pixels.
pub struct Canvas<'a> {
    dc: HDC,
    _target: PhantomData<&'a ()>,
}

impl Canvas<'_> {
    pub fn fill_rect(&self, rect: RECT, color: Color) {
        // SAFETY: a brush created and deleted here; `rect` is a local.
        unsafe {
            let brush = CreateSolidBrush(colorref(color));
            FillRect(self.dc, &rect, brush);
            let _ = DeleteObject(brush.into());
        }
    }

    /// A filled rectangle with corners of `radius` device pixels.
    pub fn fill_round_rect(&self, rect: RECT, radius: i32, color: Color) {
        // SAFETY: the brush and the stock pen are selected and the old objects restored before
        // the brush is deleted. Without a pen, GDI leaves out the right and bottom edge, hence
        // the extra pixel.
        unsafe {
            let brush = CreateSolidBrush(colorref(color));
            let old_brush = SelectObject(self.dc, brush.into());
            let old_pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
            let d = radius * 2;
            let _ = RoundRect(
                self.dc,
                rect.left,
                rect.top,
                rect.right + 1,
                rect.bottom + 1,
                d,
                d,
            );
            SelectObject(self.dc, old_pen);
            SelectObject(self.dc, old_brush);
            let _ = DeleteObject(brush.into());
        }
    }

    /// The outline of a rounded rectangle, `width` device pixels inside `rect`.
    pub fn stroke_round_rect(&self, rect: RECT, radius: i32, width: i32, color: Color) {
        // SAFETY: as in `fill_round_rect`, with a pen created here and the stock hollow brush.
        unsafe {
            let pen = CreatePen(PS_INSIDEFRAME, width.max(1), colorref(color));
            let old_pen = SelectObject(self.dc, pen.into());
            let old_brush = SelectObject(self.dc, GetStockObject(NULL_BRUSH));
            let d = radius * 2;
            let _ = RoundRect(self.dc, rect.left, rect.top, rect.right, rect.bottom, d, d);
            SelectObject(self.dc, old_brush);
            SelectObject(self.dc, old_pen);
            let _ = DeleteObject(pen.into());
        }
    }

    pub fn fill_ellipse(&self, rect: RECT, color: Color) {
        // SAFETY: as in `fill_round_rect`.
        unsafe {
            let brush = CreateSolidBrush(colorref(color));
            let old_brush = SelectObject(self.dc, brush.into());
            let old_pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
            let _ = Ellipse(
                self.dc,
                rect.left,
                rect.top,
                rect.right + 1,
                rect.bottom + 1,
            );
            SelectObject(self.dc, old_pen);
            SelectObject(self.dc, old_brush);
            let _ = DeleteObject(brush.into());
        }
    }

    /// A line from `from` to `to` (device pixels), `width` wide with round ends.
    pub fn line(&self, from: (f32, f32), to: (f32, f32), width: f32, color: Color) {
        self.polyline(&[from, to], width, color);
    }

    /// Connected lines through `points` (device pixels), `width` wide with round ends and joins,
    /// as SVG strokes with `stroke-linecap: round` are drawn.
    pub fn polyline(&self, points: &[(f32, f32)], width: f32, color: Color) {
        if points.len() < 2 {
            return;
        }
        let points: Vec<POINT> = points
            .iter()
            .map(|&(x, y)| POINT {
                x: x.round() as i32,
                y: y.round() as i32,
            })
            .collect();
        let brush = LOGBRUSH {
            lbStyle: BS_SOLID,
            lbColor: colorref(color),
            lbHatch: 0,
        };
        // SAFETY: a pen created and deleted here, selected out again before; `points` and `brush`
        // are locals that outlive the calls.
        unsafe {
            let pen = ExtCreatePen(
                PS_GEOMETRIC | PS_SOLID | PS_ENDCAP_ROUND | PS_JOIN_ROUND,
                width.round().max(1.0) as u32,
                &brush,
                None,
            );
            if pen.is_invalid() {
                return;
            }
            let old = SelectObject(self.dc, pen.into());
            let _ = Polyline(self.dc, &points);
            SelectObject(self.dc, old);
            let _ = DeleteObject(pen.into());
        }
    }

    /// Fills the polygons, each a closed list of points, with the even-odd rule (SVG's
    /// `fill-rule: evenodd`): a polygon inside another cuts a hole.
    pub fn fill_polygons(&self, polygons: &[Vec<(f32, f32)>], color: Color) {
        let mut points = Vec::new();
        let mut counts = Vec::new();
        for polygon in polygons.iter().filter(|p| p.len() >= 3) {
            counts.push(polygon.len() as i32);
            points.extend(polygon.iter().map(|&(x, y)| POINT {
                x: x.round() as i32,
                y: y.round() as i32,
            }));
        }
        if counts.is_empty() {
            return;
        }
        // SAFETY: as in `fill_round_rect`; `points` holds as many points as `counts` adds up to.
        unsafe {
            let brush = CreateSolidBrush(colorref(color));
            let old_brush = SelectObject(self.dc, brush.into());
            let old_pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
            let old_mode = SetPolyFillMode(self.dc, ALTERNATE);
            let _ = PolyPolygon(self.dc, points.as_ptr(), &counts);
            SetPolyFillMode(
                self.dc,
                windows::Win32::Graphics::Gdi::CREATE_POLYGON_RGN_MODE(old_mode),
            );
            SelectObject(self.dc, old_pen);
            SelectObject(self.dc, old_brush);
            let _ = DeleteObject(brush.into());
        }
    }

    pub fn text(&self, text: &str, rect: RECT, font: &Font, color: Color, layout: TextLayout) {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        let mut rect = rect;
        let format: DRAW_TEXT_FORMAT = DT_NOPREFIX
            | match layout {
                TextLayout::Left => DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
                TextLayout::Center => DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
                TextLayout::Wrap => DT_LEFT | DT_WORDBREAK,
                TextLayout::Right => DT_RIGHT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
            };
        // SAFETY: the font is valid and selected back out before returning; `units` and `rect`
        // are locals (DT_END_ELLIPSIS without DT_MODIFYSTRING leaves `units` unchanged).
        unsafe {
            let old = SelectObject(self.dc, font.handle.into());
            SetBkMode(self.dc, TRANSPARENT);
            SetTextColor(self.dc, colorref(color));
            DrawTextW(self.dc, &mut units, &mut rect, format);
            SelectObject(self.dc, old);
        }
    }
}

struct Buffer {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
}

/// One `WM_PAINT`: `BeginPaint` on creation, the buffer copied to the window and `EndPaint` on
/// drop. Without a buffer (out of GDI resources) it draws straight to the window, which may
/// flicker but never leaves the window unpainted.
pub struct Paint {
    window: Window,
    ps: PAINTSTRUCT,
    buffer: Option<Buffer>,
    width: i32,
    height: i32,
}

impl Paint {
    pub fn begin(window: Window) -> Paint {
        let mut ps = PAINTSTRUCT::default();
        // SAFETY: `ps` is a local that lives in the returned value until EndPaint in `drop`.
        let target = unsafe { BeginPaint(window.hwnd(), &mut ps) };
        let client = window.client_rect();
        let (width, height) = (client.right.max(1), client.bottom.max(1));
        let buffer = if target.is_invalid() {
            None
        } else {
            // SAFETY: a memory DC and bitmap compatible with the paint target; both are released
            // in `drop`, after the old bitmap is selected back.
            unsafe {
                let dc = CreateCompatibleDC(Some(target));
                let bitmap = CreateCompatibleBitmap(target, width, height);
                if dc.is_invalid() || bitmap.is_invalid() {
                    if !bitmap.is_invalid() {
                        let _ = DeleteObject(bitmap.into());
                    }
                    if !dc.is_invalid() {
                        let _ = DeleteDC(dc);
                    }
                    None
                } else {
                    let old = SelectObject(dc, bitmap.into());
                    Some(Buffer { dc, bitmap, old })
                }
            }
        };
        Paint {
            window,
            ps,
            buffer,
            width,
            height,
        }
    }

    pub fn canvas(&self) -> Canvas<'_> {
        Canvas {
            dc: self.buffer.as_ref().map_or(self.ps.hdc, |b| b.dc),
            _target: PhantomData,
        }
    }
}

impl Drop for Paint {
    fn drop(&mut self) {
        if let Some(b) = self.buffer.take() {
            // SAFETY: both DCs are valid until here; the bitmap is selected out before it and
            // the memory DC are deleted.
            unsafe {
                let _ = BitBlt(
                    self.ps.hdc,
                    0,
                    0,
                    self.width,
                    self.height,
                    Some(b.dc),
                    0,
                    0,
                    SRCCOPY,
                );
                SelectObject(b.dc, b.old);
                let _ = DeleteObject(b.bitmap.into());
                let _ = DeleteDC(b.dc);
            }
        }
        // SAFETY: ends the paint begun in `begin` with the same structure.
        let _ = unsafe { EndPaint(self.window.hwnd(), &self.ps) };
    }
}

/// Drawing straight onto a window outside its `WM_PAINT`, over what a control drew itself (the
/// editor's task boxes over RichEdit). Unbuffered; the window's DC is released when dropped, and
/// the clip set by [`WindowDc::clip`] goes with it.
pub struct WindowDc {
    hwnd: HWND,
    dc: HDC,
    saved: i32,
}

impl WindowDc {
    pub fn get(window: Window) -> Option<WindowDc> {
        let hwnd = window.hwnd();
        // SAFETY: the window's own DC, released in `drop`; its state is saved first, so the clip
        // never outlives this value.
        unsafe {
            let dc = GetDC(Some(hwnd));
            if dc.is_invalid() {
                return None;
            }
            let saved = SaveDC(dc);
            Some(WindowDc { hwnd, dc, saved })
        }
    }

    /// Limits the drawing to `rect` in client pixels.
    pub fn clip(&self, rect: RECT) {
        // SAFETY: a valid DC of this value.
        unsafe { IntersectClipRect(self.dc, rect.left, rect.top, rect.right, rect.bottom) };
    }

    pub fn canvas(&self) -> Canvas<'_> {
        Canvas {
            dc: self.dc,
            _target: PhantomData,
        }
    }
}

impl Drop for WindowDc {
    fn drop(&mut self) {
        // SAFETY: restores the state saved in `get` and releases the DC it got, once.
        unsafe {
            let _ = RestoreDC(self.dc, self.saved);
            ReleaseDC(Some(self.hwnd), self.dc);
        }
    }
}
