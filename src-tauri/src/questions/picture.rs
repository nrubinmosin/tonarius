//! The pictures of a question page: PNG, still, of bounded size, and drawn anew
//! before they are kept, so that what is kept is pixels and no more. What a
//! picture says of its size is checked before anything is decoded, and the
//! decoder is given the chunks that make up the picture alone: a text or a
//! color profile, which it would unpack, never gets there.

use base64::{engine::general_purpose::STANDARD, Engine};
use std::io::{Cursor, Read};

/// One picture as it is handed over, and all of a page's.
pub(super) const ONE_MAX: usize = 512 << 10;
pub(super) const ALL_MAX: usize = 2 << 20;
pub(super) const SIDE_MAX: u32 = 2048;
/// All of a page's.
pub(super) const PIXELS_MAX: u32 = 8_000_000;
/// One picture as it is kept. A palette is drawn out, so it may be larger than
/// what came.
pub(super) const KEPT_MAX: usize = 1 << 20;

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const NOT_PNG: &str = "the picture is no whole PNG";

/// A picture by its chunks, not decoded yet.
#[derive(Debug)]
pub(super) struct Plain {
    pub width: u32,
    pub height: u32,
    /// How many bytes its rows come to, before they are packed.
    rows: u64,
    /// Its `IDAT` chunks together: the rows, packed.
    packed: Vec<u8>,
    /// A PNG of the chunks that make up the picture.
    png: Vec<u8>,
}

/// The picture in `base64`, and how many bytes of PNG it came in.
pub(super) fn plain(base64: &str) -> Result<(Plain, usize), &'static str> {
    const TOO_LARGE: &str = "the picture is over 512 KiB";
    if base64.len() > ONE_MAX.div_ceil(3) * 4 {
        return Err(TOO_LARGE);
    }
    let bytes = STANDARD.decode(base64).map_err(|_| "the picture is not in strict base64")?;
    if bytes.len() > ONE_MAX {
        return Err(TOO_LARGE);
    }
    let mut rest = bytes.strip_prefix(SIGNATURE).ok_or(NOT_PNG)?;
    let mut png = SIGNATURE.to_vec();
    let mut packed = Vec::new();
    let mut size = None;
    loop {
        // Length, name, data, checksum.
        let (length, after) = rest.split_first_chunk::<4>().ok_or(NOT_PNG)?;
        let length = u32::from_be_bytes(*length) as usize;
        let name = *after.first_chunk::<4>().ok_or(NOT_PNG)?;
        let data = after[4..].get(..length).ok_or(NOT_PNG)?;
        let end = length.checked_add(12).filter(|end| *end <= rest.len()).ok_or(NOT_PNG)?;
        let (chunk, next) = rest.split_at(end);
        match (&name, size) {
            (b"IHDR", None) => size = Some(size_of(data)?),
            (_, None) | (b"IHDR", Some(_)) => return Err(NOT_PNG),
            (b"acTL" | b"fcTL" | b"fdAT", _) => return Err("the picture is animated"),
            // 1 to 256 colors of three bytes: on any other length the decoder
            // panics (png 0.18.1, `create_rgba_palette`).
            (b"PLTE", _) if data.len() % 3 != 0 || !(3..=768).contains(&data.len()) => return Err(NOT_PNG),
            (b"IDAT", _) => packed.extend_from_slice(data),
            (b"PLTE" | b"tRNS" | b"IEND", _) => {}
            // A capital first letter: a picture cannot be drawn without it.
            _ if name[0].is_ascii_uppercase() => return Err(NOT_PNG),
            _ => {
                rest = next;
                continue;
            }
        }
        png.extend_from_slice(chunk);
        rest = next;
        if &name == b"IEND" {
            break;
        }
    }
    let (true, Some((width, height, rows))) = (rest.is_empty(), size) else { return Err(NOT_PNG) };
    Ok((Plain { width, height, rows, packed, png }, bytes.len()))
}

/// The picture's width and height, and what its rows come to.
fn size_of(header: &[u8]) -> Result<(u32, u32, u64), &'static str> {
    let side = |at: usize| header.get(at..at + 4).and_then(|side| side.try_into().ok()).map(u32::from_be_bytes);
    let (13, Some(width), Some(height)) = (header.len(), side(0), side(4)) else { return Err(NOT_PNG) };
    if width == 0 || height == 0 {
        return Err(NOT_PNG);
    }
    if width > SIDE_MAX || height > SIDE_MAX {
        return Err("the picture is over 2048 pixels wide or high");
    }
    let channels = match header[9] {
        0 | 3 => 1,
        4 => 2,
        2 => 3,
        6 => 4,
        _ => return Err(NOT_PNG),
    };
    if ![1, 2, 4, 8, 16].contains(&header[8]) {
        return Err(NOT_PNG);
    }
    let bits = u64::from(header[8]) * channels;
    // Where the pixels of a pass begin and how far apart they are, across and
    // down: one pass for all, or Adam7's.
    let passes: &[[u32; 4]] = match header[12] {
        0 => &[[0, 0, 1, 1]],
        1 => &[[0, 0, 8, 8], [4, 0, 8, 8], [0, 4, 4, 8], [2, 0, 4, 4], [0, 2, 2, 4], [1, 0, 2, 2], [0, 1, 1, 2]],
        _ => return Err(NOT_PNG),
    };
    let rows = passes.iter().map(|[left, top, across, down]| {
        let wide = u64::from(width.saturating_sub(*left).div_ceil(*across));
        let high = u64::from(height.saturating_sub(*top).div_ceil(*down));
        // Each row begins with a byte for its filter; a pass with no pixels has none.
        if wide == 0 {
            0
        } else {
            high * (1 + (wide * bits).div_ceil(8))
        }
    });
    Ok((width, height, rows.sum()))
}

impl Plain {
    pub fn pixels(&self) -> u32 {
        self.width * self.height
    }

    /// Refuses a picture whose rows are more or fewer than its size says: the
    /// decoder takes the rows it wants and leaves the rest unsaid.
    fn has_its_rows(&self) -> Result<(), &'static str> {
        // Past the two bytes that zlib puts before the packed ones. Its
        // checksum behind them is the decoder's to look at.
        let packed = self.packed.get(2..).ok_or(NOT_PNG)?;
        let mut rows = flate2::read::DeflateDecoder::new(packed).take(self.rows + 1);
        match std::io::copy(&mut rows, &mut std::io::sink()).map_err(|_| NOT_PNG)? {
            there if there > self.rows => Err("the picture has more in it than its size says"),
            there if there < self.rows => Err(NOT_PNG),
            _ => Ok(()),
        }
    }

    /// The picture as it is kept: the same pixels, eight bits to a channel.
    pub fn redraw(self) -> Result<Vec<u8>, &'static str> {
        self.has_its_rows()?;
        let mut decoder = png::Decoder::new(Cursor::new(&self.png));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|_| NOT_PNG)?;
        // Four bytes for each pixel that was counted, at most.
        let most = self.pixels() as usize * 4;
        let size = reader.output_buffer_size().filter(|size| *size <= most).ok_or(NOT_PNG)?;
        let mut pixels = vec![0; size];
        let drawn = reader.next_frame(&mut pixels).map_err(|_| NOT_PNG)?;
        if (drawn.width, drawn.height) != (self.width, self.height) {
            return Err(NOT_PNG);
        }
        let mut kept = Vec::new();
        let mut encoder = png::Encoder::new(&mut kept, self.width, self.height);
        encoder.set_color(drawn.color_type);
        encoder.set_depth(drawn.bit_depth);
        let written = encoder.write_header().and_then(|mut writer| {
            writer.write_image_data(&pixels[..drawn.buffer_size()])?;
            writer.finish()
        });
        written.map_err(|_| NOT_PNG)?;
        if kept.len() > KEPT_MAX {
            return Err("the picture comes to over 1 MiB once it is drawn out");
        }
        Ok(kept)
    }
}
