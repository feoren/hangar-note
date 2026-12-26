//! A part of the screen as a note (ADR 0066): the geometry and the states of the selection, the
//! crop of the captured picture and the note made of it. No screen is touched here; capturing and
//! drawing are `src-tauri/src/screen_clip.rs` (Windows only). All coordinates are physical pixels
//! of the virtual screen, which may be negative left of or above the primary monitor.

use data_encoding::BASE64;

use crate::capture::{capture_stamp, LocalTime};
use crate::i18n::{Key, Language, Translator};
use crate::images;
use crate::meta::NoteColor;
use crate::notes::NoteFolder;
use crate::service::{NotesService, ServiceError};

/// A drag shorter than this on either side is a click, not a selection.
pub const MIN_SIDE: i32 = 4;

/// Whether a part of the screen can become a note on this platform.
pub const fn available() -> bool {
    cfg!(windows)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// A rectangle, `right` and `bottom` not included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn new(left: i32, top: i32, width: i32, height: i32) -> Self {
        Self {
            left,
            top,
            right: left.saturating_add(width.max(0)),
            bottom: top.saturating_add(height.max(0)),
        }
    }

    pub fn width(&self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    pub fn height(&self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }

    /// The rectangle two corners span, whichever way it was dragged; both points are inside.
    fn spanning(a: Point, b: Point) -> Self {
        Self {
            left: a.x.min(b.x),
            top: a.y.min(b.y),
            right: a.x.max(b.x).saturating_add(1),
            bottom: a.y.max(b.y).saturating_add(1),
        }
    }

    /// The part of `self` inside `bounds`, `None` when nothing is left.
    pub fn within(&self, bounds: Rect) -> Option<Rect> {
        let cut = Rect {
            left: self.left.max(bounds.left),
            top: self.top.max(bounds.top),
            right: self.right.min(bounds.right),
            bottom: self.bottom.min(bounds.bottom),
        };
        (cut.width() > 0 && cut.height() > 0).then_some(cut)
    }
}

/// Where a selection stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Selection {
    #[default]
    Idle,
    Dragging {
        from: Point,
        to: Point,
    },
    Chosen(Rect),
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionEvent {
    Press(Point),
    Move(Point),
    Release(Point),
    /// One whole monitor, chosen with the keyboard.
    Whole(Rect),
    Cancel,
}

impl Selection {
    /// The state after `event`; `bounds` is the captured picture. A chosen or cancelled
    /// selection stays as it is.
    pub fn after(self, event: SelectionEvent, bounds: Rect) -> Self {
        match (self, event) {
            (Self::Chosen(_) | Self::Cancelled, _) => self,
            (_, SelectionEvent::Cancel) => Self::Cancelled,
            (Self::Idle, SelectionEvent::Press(at)) => Self::Dragging { from: at, to: at },
            (Self::Dragging { from, .. }, SelectionEvent::Move(to)) => Self::Dragging { from, to },
            (Self::Dragging { from, .. }, SelectionEvent::Release(to)) => {
                match Rect::spanning(from, to).within(bounds) {
                    Some(rect) if rect.width() >= MIN_SIDE && rect.height() >= MIN_SIDE => {
                        Self::Chosen(rect)
                    }
                    _ => Self::Idle,
                }
            }
            (_, SelectionEvent::Whole(monitor)) => {
                monitor.within(bounds).map_or(self, Self::Chosen)
            }
            _ => self,
        }
    }

    /// The rectangle to draw: the one being dragged or the chosen one.
    pub fn shown(&self, bounds: Rect) -> Option<Rect> {
        match *self {
            Self::Dragging { from, to } => Rect::spanning(from, to).within(bounds),
            Self::Chosen(rect) => Some(rect),
            Self::Idle | Self::Cancelled => None,
        }
    }

    /// Whether nothing more can happen.
    pub fn is_over(&self) -> bool {
        matches!(self, Self::Chosen(_) | Self::Cancelled)
    }
}

/// The font height of the hint on a monitor of `width` by `height`: by the smaller side, and small
/// enough that the line, `text_width` wide at a height of `probe`, fits with its box.
pub fn hint_height(width: i32, height: i32, text_width: i32, probe: i32) -> i32 {
    let by_side = (width.min(height) / 55).max(16);
    // The box adds half a height on either side, so the whole is (text + probe) / probe heights.
    let room = i64::from(width) * 9 / 10 * i64::from(probe);
    let line = i64::from(text_width) + i64::from(probe);
    let by_width = i32::try_from(room / line.max(1)).unwrap_or(i32::MAX);
    by_side.min(by_width).max(1)
}

/// The pixels of `selection` out of `pixels`, a top down picture of `frame` with four bytes per
/// pixel; `None` when the picture does not match its size or nothing of the selection is in it.
pub fn crop(pixels: &[u8], frame: Rect, selection: Rect) -> Option<(u32, u32, Vec<u8>)> {
    let width = usize::try_from(frame.width()).ok()?;
    let height = usize::try_from(frame.height()).ok()?;
    if pixels.len() != width.checked_mul(height)?.checked_mul(4)? {
        return None;
    }
    let cut = selection.within(frame)?;
    let left = usize::try_from(cut.left - frame.left).ok()?;
    let top = usize::try_from(cut.top - frame.top).ok()?;
    let (cut_width, cut_height) = (
        usize::try_from(cut.width()).ok()?,
        usize::try_from(cut.height()).ok()?,
    );
    let mut cropped = Vec::with_capacity(cut_width * cut_height * 4);
    for row in top..top + cut_height {
        let start = (row * width + left) * 4;
        cropped.extend_from_slice(pixels.get(start..start + cut_width * 4)?);
    }
    Some((
        u32::try_from(cut_width).ok()?,
        u32::try_from(cut_height).ok()?,
        cropped,
    ))
}

/// The picture darkened, for everything outside the selection.
pub fn dimmed(pixels: &[u8]) -> Vec<u8> {
    let mut dark = pixels.to_vec();
    for byte in &mut dark {
        *byte = (u16::from(*byte) * 11 / 20) as u8;
    }
    dark
}

/// The note of the picture `image` (a PNG or JPEG file) in General, titled in `language` with the
/// time, in `color`. Answers its ID. The text is the image link alone, so the text in the picture
/// is found by search through text recognition (ADR 0051).
pub fn clip_note(
    service: &NotesService,
    image: &[u8],
    language: Option<&str>,
    color: NoteColor,
    time: LocalTime,
) -> Result<String, ClipError> {
    let general = NoteFolder::general();
    let language = language
        .and_then(Language::from_code)
        .unwrap_or(Language::En);
    let title = format!(
        "{} {}",
        Translator::new(language).t(Key::ScreenClipTitle),
        capture_stamp(time, language.code())
    );
    // The note first: when it cannot be made, no picture is left without one. The picture is
    // checked before, so storing it fails only for the disk; then the new note goes to the trash.
    let name = images::ImageName::of(image).ok_or(images::ImageError::Type)?;
    images::check_size(name.kind(), image)?;
    let text = format!("![]({})\n", name.address());
    let id = service.create_with_text(&general, &title, &text, color)?;
    if let Err(error) = images::add(service.store(), &general, &BASE64.encode(image)) {
        if let Err(undo) = service.delete(&general, &id) {
            eprintln!("hangar-note: an empty screen clip stays: {}", undo.code());
        }
        return Err(error.into());
    }
    Ok(id)
}

#[derive(Debug, thiserror::Error)]
pub enum ClipError {
    #[error(transparent)]
    Image(#[from] images::ImageError),
    #[error(transparent)]
    Note(#[from] ServiceError),
}

impl ClipError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Image(error) => error.code(),
            Self::Note(error) => error.code(),
        }
    }
}

#[cfg(test)]
#[path = "screen_clip_tests.rs"]
mod tests;
