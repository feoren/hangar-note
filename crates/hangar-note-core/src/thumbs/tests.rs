use std::collections::HashMap;
use std::io::Cursor;

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

use super::*;
use crate::test_support::TempDir;

/// A picture of one color as a PNG file.
pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
    let picture = RgbaImage::from_pixel(width, height, Rgba([20, 120, 220, 255]));
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(picture)
        .write_to(&mut out, ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

fn name(bytes: &[u8]) -> ImageName {
    ImageName::of(bytes).unwrap()
}

#[test]
fn takes_the_first_image_a_note_shows() {
    let a = name(&png(1, 1)).address();
    let b = name(&png(2, 1)).address();
    let both = format!("Text\n\n![one|400]({a}) and ![two]({b})");
    assert_eq!(first_image(&both).unwrap().address(), a);
    // A plain link, code and a mention show no image.
    let other = format!("[file]({a})\n```\n![in code]({a})\n```\n{a}\n![shown]({b})");
    assert_eq!(first_image(&other).unwrap().address(), b);
    assert_eq!(first_image("![x](https://example.test/a.png)"), None);
    assert_eq!(first_image("![x](assets/../secret.png)"), None);
    assert_eq!(first_image("![x](assets/"), None);
    assert_eq!(first_image("plain"), None);
}

#[test]
fn renders_a_small_square_and_nothing_for_a_broken_file() {
    let small = render(ImageKind::Png, &png(400, 100)).unwrap();
    let picture = image::load_from_memory(&small).unwrap();
    assert_eq!(
        (picture.width(), picture.height()),
        (THUMB_SIDE, THUMB_SIDE)
    );
    let whole = png(40, 40);
    assert!(render(ImageKind::Png, &whole[..whole.len() / 2]).is_none());
    assert!(render(ImageKind::Jpeg, &whole).is_none());
}

#[test]
fn keeps_one_file_a_note_and_drops_it_with_the_note() {
    let dir = TempDir::new("thumbs-cache");
    let store = ThumbStore::new(dir.path().to_path_buf());
    let (first, second) = (name(&png(1, 1)), name(&png(2, 1)));
    let thumb = render(ImageKind::Png, &png(8, 8)).unwrap();
    assert!(store.put("general", "a", &first, &thumb, || true));
    assert_eq!(store.get("general", "a", &first), Some(thumb.clone()));
    assert!(store.put("general", "a", &second, &thumb, || true));
    assert_eq!(store.get("general", "a", &first), None);
    // Nothing is written for a note that went away meanwhile.
    assert!(!store.put("general", "b", &first, &thumb, || false));
    assert_eq!(store.get("general", "b", &first), None);
    store.put("general", "b", &first, &thumb, || true);
    store.put("other", "c", &first, &thumb, || true);
    store.retain("general", &HashMap::from([("b", first.hash().to_owned())]));
    assert_eq!(store.get("general", "a", &second), None);
    assert!(store.get("general", "b", &first).is_some());
    assert!(store.get("other", "c", &first).is_some());
    store.remove("general", "b").unwrap();
    assert_eq!(store.get("general", "b", &first), None);
}

#[test]
fn the_oldest_go_first_when_the_cache_is_full() {
    let dir = TempDir::new("thumbs-trim");
    let store = ThumbStore::new(dir.path().to_path_buf());
    let image = name(&png(1, 1));
    for id in ["a", "b", "c"] {
        store.put("general", id, &image, b"\x89PNG\r\n\x1a\n", || true);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    store.trim(2);
    assert_eq!(store.get("general", "a", &image), None);
    assert!(store.get("general", "b", &image).is_some());
    assert!(store.get("general", "c", &image).is_some());
}

/// The largest block this thread asked for since the last reset: with plenty of memory an
/// oversized request succeeds, so only its size tells.
mod asked {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static LARGEST: Cell<usize> = const { Cell::new(0) };
    }

    struct Watching;

    fn note(size: usize) {
        // `try_with`: the allocator also runs while a thread is torn down.
        let _ = LARGEST.try_with(|largest| largest.set(largest.get().max(size)));
    }

    // SAFETY: every call goes to the system allocator unchanged; only the size is remembered, in a
    // thread local that needs no allocation itself.
    unsafe impl GlobalAlloc for Watching {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            note(layout.size());
            System.alloc(layout)
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            note(layout.size());
            System.alloc_zeroed(layout)
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
            note(new_size);
            System.realloc(ptr, layout, new_size)
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            System.dealloc(ptr, layout);
        }
    }

    #[global_allocator]
    static ALLOCATOR: Watching = Watching;

    pub fn largest_during<T>(work: impl FnOnce() -> T) -> (T, usize) {
        LARGEST.set(0);
        let done = work();
        (done, LARGEST.get())
    }
}

fn chunk(name: &[u8; 4], claimed: u32, data: &[u8]) -> Vec<u8> {
    let mut out = name.to_vec();
    out.extend(claimed.to_le_bytes());
    out.extend(data);
    if data.len() % 2 == 1 {
        out.push(0);
    }
    out
}

fn sized_chunk(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
    chunk(name, u32::try_from(data.len()).unwrap(), data)
}

/// The length the harmless files below claim for their four bytes of metadata.
const CLAIMED: u32 = 512 * 1024 * 1024;

/// A small lossless WebP whose metadata claims far more bytes than the file has, beside the
/// picture or inside the first frame of an animation.
fn webp_with_a_false_length(animated: bool) -> Vec<u8> {
    let mut plain = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(RgbaImage::from_pixel(8, 8, Rgba([20, 120, 220, 255])))
        .write_to(&mut plain, ImageFormat::WebP)
        .unwrap();
    let picture = plain.into_inner().split_off(12);
    assert_eq!(&picture[..4], b"VP8L");
    let metadata = chunk(b"EXIF", CLAIMED, b"none");
    // Flags (animation 0x02, EXIF 0x08), three reserved bytes, the canvas minus one.
    let flags = if animated { 0x02 } else { 0x08 };
    let mut body = sized_chunk(b"VP8X", &[flags, 0, 0, 0, 7, 0, 0, 7, 0, 0]);
    if animated {
        body.extend(sized_chunk(b"ANIM", &[0; 6]));
        // Place, size minus one, duration, blending.
        let mut frame = vec![0, 0, 0, 0, 0, 0, 7, 0, 0, 7, 0, 0, 100, 0, 0, 0];
        // First: image-webp does not look for it behind the picture.
        frame.extend(&metadata);
        frame.extend(&picture);
        body.extend(sized_chunk(b"ANMF", &frame));
    } else {
        body.extend(&picture);
        body.extend(&metadata);
    }
    let mut file = b"RIFF".to_vec();
    file.extend(u32::try_from(body.len() + 4).unwrap().to_le_bytes());
    file.extend(b"WEBP");
    file.extend(body);
    file
}

#[test]
fn a_false_length_in_a_webp_asks_for_no_memory() {
    for animated in [false, true] {
        let file = webp_with_a_false_length(animated);
        crate::images::check_size(ImageKind::Webp, &file).unwrap();
        let (drawn, largest) = asked::largest_during(|| render(ImageKind::Webp, &file));
        // A frame that begins with something else than its picture shows none.
        assert_eq!(drawn.is_some(), !animated);
        assert!(largest < 4 * 1024 * 1024, "animated: {animated}: {largest}");
    }
}
