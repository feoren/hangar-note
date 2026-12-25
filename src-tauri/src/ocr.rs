//! Windows' own text recognition (`Windows.Media.Ocr`, ADR 0051): on this computer, with the
//! languages of its language packs, without a package identity. Blocking, so only on a thread of
//! its own, never the main one. Images are decoded only in a process of its own ([`recognize`]
//! starts this program as [`worker`], the core's `ocr_child` watches it). Nothing recognized is
//! logged.

use std::process::{Command, ExitCode};

use hangar_note_core::ocr_child::{self, Failure};

/// Why no text came out in the reader's own process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcrError {
    /// Not Windows.
    Unsupported,
    /// No installed language can be recognized.
    NoLanguage,
    /// The image could not be decoded or recognized.
    Failed,
}

/// The lines of text in the image file `bytes`, read by a process of its own.
pub fn recognize(bytes: Vec<u8>) -> Result<String, Failure> {
    let program = std::env::current_exe().map_err(|_| Failure::NotStarted)?;
    let mut command = Command::new(program);
    command.arg(ocr_child::ARG);
    ocr_child::read_with(command, bytes, ocr_child::LIMITS)
}

/// The reader's process: the image on stdin, its text on stdout. Called at the very start of
/// `main`, before anything of the app (single instance, data folder, settings).
pub fn worker() -> ExitCode {
    use std::io::{Read as _, Write as _};
    let mut bytes = Vec::new();
    let limit = hangar_note_core::images::MAX_IMAGE_BYTES as u64 + 1;
    let read = std::io::stdin().lock().take(limit).read_to_end(&mut bytes);
    let text = match read {
        Ok(_) if (bytes.len() as u64) < limit => recognize_here(&bytes),
        _ => Err(OcrError::Failed),
    };
    let code = match text {
        Ok(text) => {
            let mut out = std::io::stdout().lock();
            match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
                Ok(()) => ocr_child::EXIT_TEXT,
                Err(_) => ocr_child::EXIT_FAILED,
            }
        }
        Err(OcrError::NoLanguage) => ocr_child::EXIT_NO_LANGUAGE,
        Err(OcrError::Unsupported | OcrError::Failed) => ocr_child::EXIT_FAILED,
    };
    ExitCode::from(code)
}

#[cfg(windows)]
pub use platform::engine_tag;
#[cfg(windows)]
use platform::recognize_here;

#[cfg(not(windows))]
pub fn engine_tag() -> Result<String, OcrError> {
    Err(OcrError::Unsupported)
}

#[cfg(not(windows))]
fn recognize_here(_bytes: &[u8]) -> Result<String, OcrError> {
    Err(OcrError::Unsupported)
}

#[cfg(windows)]
mod platform {
    use hangar_note_core::images::{self, ImageKind, MAX_IMAGE_PIXELS, MAX_IMAGE_SIDE};
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
        ExifOrientationMode,
    };
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

    use super::OcrError;

    /// The engine for the person's languages, else for the first installed one.
    fn engine() -> Result<OcrEngine, OcrError> {
        if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
            return Ok(engine);
        }
        let first = OcrEngine::AvailableRecognizerLanguages()
            .and_then(|languages| languages.GetAt(0))
            .map_err(|_| OcrError::NoLanguage)?;
        OcrEngine::TryCreateFromLanguage(&first).map_err(|_| OcrError::NoLanguage)
    }

    /// The language tag texts are read with now.
    pub fn engine_tag() -> Result<String, OcrError> {
        let tag = engine()?
            .RecognizerLanguage()
            .and_then(|language| language.LanguageTag())
            .map_err(|_| OcrError::Failed)?;
        Ok(tag.to_string())
    }

    /// The lines of text in the image file `bytes`, one per line; empty without any. Only the
    /// decoder of the format the bytes begin with is used, never one Windows would pick.
    pub fn recognize_here(bytes: &[u8]) -> Result<String, OcrError> {
        let kind = ImageKind::of(bytes).ok_or(OcrError::Failed)?;
        images::check_size(kind, bytes).map_err(|_| OcrError::Failed)?;
        let engine = engine()?;
        read(&engine, kind, bytes).map_err(|_| OcrError::Failed)
    }

    fn decoder_of(kind: ImageKind) -> windows::core::Result<windows::core::GUID> {
        match kind {
            ImageKind::Png => BitmapDecoder::PngDecoderId(),
            ImageKind::Jpeg => BitmapDecoder::JpegDecoderId(),
            ImageKind::Gif => BitmapDecoder::GifDecoderId(),
            ImageKind::Webp => BitmapDecoder::WebpDecoderId(),
        }
    }

    fn read(engine: &OcrEngine, kind: ImageKind, bytes: &[u8]) -> windows::core::Result<String> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(bytes)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let decoder = BitmapDecoder::CreateWithIdAsync(decoder_of(kind)?, &stream)?.join()?;
        let (width, height) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
        // The decoder's own word on the size counts too, not only the header read before.
        if width.max(height) > MAX_IMAGE_SIDE
            || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS
        {
            return Err(windows::core::Error::empty());
        }
        // The engine takes no side beyond its limit; a larger image is scaled to it.
        let limit = OcrEngine::MaxImageDimension()?;
        let longest = width.max(height).max(1);
        let transform = BitmapTransform::new()?;
        if longest > limit {
            let scaled =
                |side: u32| (u64::from(side) * u64::from(limit) / u64::from(longest)).max(1) as u32;
            transform.SetScaledWidth(scaled(width))?;
            transform.SetScaledHeight(scaled(height))?;
        }
        let bitmap = decoder
            .GetSoftwareBitmapTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &transform,
                ExifOrientationMode::RespectExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?;
        let result = engine.RecognizeAsync(&bitmap)?.join()?;
        let mut text = String::new();
        for line in result.Lines()? {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&line.Text()?.to_string());
        }
        Ok(text)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use hangar_note_core::images::ImageKind;

    /// 5 x 7 glyphs, one byte per row.
    fn glyph(c: char) -> [u8; 7] {
        match c {
            'H' => [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
            'E' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f],
            'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f],
            'O' => [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
            'T' => [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
            _ => [0; 7],
        }
    }

    fn crc(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |mut crc, &byte| {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & (0u32.wrapping_sub(crc & 1)));
            }
            crc
        })
    }

    fn chunk(png: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        png.extend((data.len() as u32).to_be_bytes());
        let body = [kind, data].concat();
        png.extend(&body);
        png.extend(crc(&body).to_be_bytes());
    }

    /// Width, height and grey pixels of black `text` on white.
    fn picture(text: &str, scale: usize) -> (usize, usize, Vec<u8>) {
        let width = (text.len() * 6 + 4) * scale;
        let height = 11 * scale;
        let mut grey = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let (cx, cy) = (x / scale, y / scale);
                let ink = (2..9).contains(&cy)
                    && cx >= 2
                    && (cx - 2) % 6 < 5
                    && text
                        .chars()
                        .nth((cx - 2) / 6)
                        .is_some_and(|c| glyph(c)[cy - 2] & (0x10 >> ((cx - 2) % 6)) != 0);
                grey.push(if ink { 0 } else { 255 });
            }
        }
        (width, height, grey)
    }

    /// A grey PNG of [`picture`], its zlib stream in stored blocks.
    fn png(text: &str, scale: usize) -> Vec<u8> {
        let (width, height, grey) = picture(text, scale);
        let mut raw = Vec::new();
        for row in grey.chunks(width) {
            raw.push(0);
            raw.extend(row);
        }
        let mut zlib = vec![0x78, 0x01];
        let blocks = raw.chunks(0xffff).count();
        for (i, block) in raw.chunks(0xffff).enumerate() {
            zlib.push(u8::from(i + 1 == blocks));
            let len = block.len() as u16;
            zlib.extend(len.to_le_bytes());
            zlib.extend((!len).to_le_bytes());
            zlib.extend(block);
        }
        let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), &byte| {
            let a = (a + u32::from(byte)) % 65_521;
            (a, (b + a) % 65_521)
        });
        zlib.extend(((b << 16) | a).to_be_bytes());
        let mut header = Vec::new();
        header.extend((width as u32).to_be_bytes());
        header.extend((height as u32).to_be_bytes());
        header.extend([8, 0, 0, 0, 0]);
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        chunk(&mut png, b"IHDR", &header);
        chunk(&mut png, b"IDAT", &zlib);
        chunk(&mut png, b"IEND", &[]);
        png
    }

    /// [`picture`] written by Windows' own encoder.
    fn encoded(encoder: windows::core::GUID, text: &str, scale: usize) -> Vec<u8> {
        use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapEncoder, BitmapPixelFormat};
        use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};

        let (width, height, grey) = picture(text, scale);
        let bgra: Vec<u8> = grey.iter().flat_map(|&v| [v, v, v, 255]).collect();
        let stream = InMemoryRandomAccessStream::new().unwrap();
        let encoder = BitmapEncoder::CreateAsync(encoder, &stream)
            .unwrap()
            .join()
            .unwrap();
        encoder
            .SetPixelData(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Ignore,
                width as u32,
                height as u32,
                96.0,
                96.0,
                &bgra,
            )
            .unwrap();
        encoder.FlushAsync().unwrap().join().unwrap();
        let size = u32::try_from(stream.Size().unwrap()).unwrap();
        let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).unwrap()).unwrap();
        reader.LoadAsync(size).unwrap().join().unwrap();
        let mut bytes = vec![0; size as usize];
        reader.ReadBytes(&mut bytes).unwrap();
        bytes
    }

    /// A lossless WebP of [`picture`]; Windows has no encoder for it. No transform and no back
    /// reference: each pixel is one bit for each of green, red and blue.
    fn webp(text: &str, scale: usize) -> Vec<u8> {
        let (width, height, grey) = picture(text, scale);
        let mut data = vec![0x2f];
        let mut bits = 0usize;
        let mut put = |value: u32, count: u32| {
            for i in 0..count {
                if bits.is_multiple_of(8) {
                    data.push(0);
                }
                *data.last_mut().unwrap() |= (((value >> i) & 1) as u8) << (bits % 8);
                bits += 1;
            }
        };
        put(width as u32 - 1, 14);
        put(height as u32 - 1, 14);
        // Alpha hint, version, no transform, no color cache, one group of prefix codes.
        put(0, 7);
        // Green, red, blue: simple codes of the two symbols 0 and 255.
        for _ in 0..3 {
            put(1, 1);
            put(1, 1);
            put(0, 1);
            put(0, 1);
            put(255, 8);
        }
        // Alpha always 255, distance unused: codes of one symbol, which take no bits.
        for symbol in [255, 0] {
            put(1, 1);
            put(0, 1);
            put(1, 1);
            put(symbol, 8);
        }
        for &v in &grey {
            put(if v == 0 { 0 } else { 0b111 }, 3);
        }
        let length = data.len() as u32;
        if data.len() % 2 == 1 {
            data.push(0);
        }
        let mut webp = b"RIFF".to_vec();
        webp.extend((12 + data.len() as u32).to_le_bytes());
        webp.extend(b"WEBPVP8L");
        webp.extend(length.to_le_bytes());
        webp.extend(data);
        webp
    }

    /// One pixel from the reference encoder, so that a fault in [`webp`] never passes for a missing
    /// codec.
    const REFERENCE_WEBP: &[u8] =
        b"RIFF\x1a\0\0\0WEBPVP8L\x0d\0\0\0\x2f\0\0\0\x10\x07\x10\x11\x11\x88\x88\xfe\x07\0";

    /// Windows brings its WebP decoder as a codec that can be missing. The list of decoders does not
    /// settle it: the CI's Windows Server lists it but failed to read the image of [`webp`]. So a
    /// file is decoded.
    fn decode_webp(bytes: &[u8]) -> windows::core::Result<()> {
        use windows::Graphics::Imaging::BitmapDecoder;
        use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(bytes)?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        stream.Seek(0)?;
        let decoder =
            BitmapDecoder::CreateWithIdAsync(BitmapDecoder::WebpDecoderId()?, &stream)?.join()?;
        decoder.GetPixelDataAsync()?.join()?;
        Ok(())
    }

    #[test]
    fn each_accepted_format_is_decoded_and_read() {
        use windows::Graphics::Imaging::BitmapEncoder;

        if engine_tag().is_err() {
            return;
        }
        let mut images = vec![
            (
                ImageKind::Jpeg,
                encoded(BitmapEncoder::JpegEncoderId().unwrap(), "HELLO HOTEL", 12),
            ),
            (
                ImageKind::Gif,
                encoded(BitmapEncoder::GifEncoderId().unwrap(), "HELLO HOTEL", 12),
            ),
        ];
        match decode_webp(REFERENCE_WEBP) {
            Ok(()) => {
                let image = webp("HELLO HOTEL", 12);
                // Its error has the code that `recognize_here` leaves out.
                decode_webp(&image).unwrap();
                images.push((ImageKind::Webp, image));
            }
            Err(error) => println!("no working WebP codec here: {error}"),
        }
        for (kind, bytes) in images {
            assert_eq!(ImageKind::of(&bytes), Some(kind));
            let text = recognize_here(&bytes).unwrap_or_else(|e| panic!("{kind:?}: {e:?}"));
            assert!(text.to_uppercase().contains("HELLO"), "{kind:?}: {text:?}");
        }
    }

    const WORKER: &str = "HANGAR_NOTE_TEST_OCR_WORKER";

    /// [`worker`] in this test binary started again; a normal test run does nothing here.
    #[test]
    fn worker_stand_in() {
        if std::env::var_os(WORKER).is_some() {
            let code = worker();
            std::process::exit(i32::from(code != ExitCode::SUCCESS));
        }
    }

    /// Runs where Windows has a language to recognize; elsewhere only the error is checked.
    #[test]
    fn text_in_a_generated_image_is_read_and_a_broken_one_fails() {
        let tag = match engine_tag() {
            Ok(tag) => tag,
            Err(error) => {
                assert_eq!(error, OcrError::NoLanguage);
                return;
            }
        };
        let limit = windows::Media::Ocr::OcrEngine::MaxImageDimension().unwrap();
        println!("recognizer {tag}, longest side {limit}");
        let text = recognize_here(&png("HELLO HOTEL", 12)).unwrap();
        println!("read {text:?}");
        assert!(text.to_uppercase().contains("HELLO"), "{text:?}");
        // Wider than the engine takes: scaled down, not refused.
        let wide = png("HELLO", limit as usize / 34 + 20);
        assert!(recognize_here(&wide).is_ok());
        assert_eq!(
            recognize_here(b"\x89PNG\r\n\x1a\nbroken"),
            Err(OcrError::Failed)
        );
        // The same through the worker, in a process of its own.
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "ocr::tests::worker_stand_in",
                "--nocapture",
                "-q",
            ])
            .env(WORKER, "1");
        let text = ocr_child::read_with(command, png("HELLO HOTEL", 12), ocr_child::LIMITS);
        assert!(text.unwrap().to_uppercase().contains("HELLO"));
    }
}
