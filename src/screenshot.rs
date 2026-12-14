//! Minimal uncompressed PNG writer and gated Settings screenshot harness helpers.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::Path;
#[cfg(any(debug_assertions, feature = "screenshot-harness"))]
use std::path::PathBuf;

const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
const MAX_DEFLATE_BLOCK: usize = 65_535;
const MAX_PNG_CHUNK_LEN: usize = 0x7FFF_FFFF;

const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            c = if (c & 1) != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            bit += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

struct ChunkCrc {
    state: u32,
}

impl ChunkCrc {
    fn new(kind: [u8; 4]) -> Self {
        let mut crc = Self { state: 0xFFFF_FFFF };
        crc.update(&kind);
        crc
    }

    fn update(&mut self, data: &[u8]) {
        for &b in data {
            let idx = ((self.state ^ u32::from(b)) & 0xFF) as usize;
            self.state = (self.state >> 8) ^ CRC_TABLE[idx];
        }
    }

    fn finish(self) -> u32 {
        !self.state
    }
}

struct Adler32 {
    s1: u32,
    s2: u32,
}

impl Adler32 {
    const MOD: u32 = 65_521;

    fn new() -> Self {
        Self { s1: 1, s2: 0 }
    }

    fn update(&mut self, data: &[u8]) {
        for &b in data {
            self.s1 = (self.s1 + u32::from(b)) % Self::MOD;
            self.s2 = (self.s2 + self.s1) % Self::MOD;
        }
    }

    fn finish(self) -> u32 {
        (self.s2 << 16) | self.s1
    }
}

/// Streams uncompressed DEFLATE stored blocks into an open `IDAT` PNG chunk
/// without holding a second copy of the image buffer in memory.
struct DeflateStreamWriter<'a, W: Write> {
    out: &'a mut W,
    crc: ChunkCrc,
    adler: Adler32,
    remaining_raw: usize,
    pending_in_block: usize,
}

impl<'a, W: Write> DeflateStreamWriter<'a, W> {
    fn begin(out: &'a mut W, total_raw: usize, idat_len: u32) -> io::Result<Self> {
        out.write_all(&idat_len.to_be_bytes())?;
        out.write_all(b"IDAT")?;
        let mut crc = ChunkCrc::new(*b"IDAT");

        let zlib_header = [0x78u8, 0x01u8];
        out.write_all(&zlib_header)?;
        crc.update(&zlib_header);

        Ok(Self {
            out,
            crc,
            adler: Adler32::new(),
            remaining_raw: total_raw,
            pending_in_block: 0,
        })
    }

    fn write_bytes(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            if self.pending_in_block == 0 {
                let block_len = self.remaining_raw.min(MAX_DEFLATE_BLOCK);
                let is_final = block_len == self.remaining_raw;
                let len_u16 = u16::try_from(block_len).map_err(|err| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("DEFLATE block overflow: {err}"),
                    )
                })?;
                let mut hdr = [0u8; 5];
                hdr[0] = u8::from(is_final);
                hdr[1..3].copy_from_slice(&len_u16.to_le_bytes());
                hdr[3..5].copy_from_slice(&(!len_u16).to_le_bytes());
                self.out.write_all(&hdr)?;
                self.crc.update(&hdr);
                self.pending_in_block = block_len;
            }

            let take = bytes.len().min(self.pending_in_block);
            let chunk = &bytes[..take];
            self.out.write_all(chunk)?;
            self.crc.update(chunk);
            self.adler.update(chunk);
            self.pending_in_block -= take;
            self.remaining_raw -= take;
            bytes = &bytes[take..];
        }
        Ok(())
    }

    fn finish(self) -> io::Result<()> {
        let mut crc = self.crc;
        let adler_bytes = self.adler.finish().to_be_bytes();
        self.out.write_all(&adler_bytes)?;
        crc.update(&adler_bytes);
        self.out.write_all(&crc.finish().to_be_bytes())
    }
}

/// Writes an RGBA8 buffer as a valid uncompressed PNG file without extra crate dependencies.
pub fn save_rgba_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> io::Result<()> {
    if width == 0 || height == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("image dimensions must be non-zero, got {width}x{height}"),
        ));
    }

    let stride = (width as usize)
        .checked_mul(4)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "image stride overflow"))?;
    let expected = (height as usize)
        .checked_mul(stride)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "image dimensions overflow"))?;
    if rgba.len() != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("expected {expected} RGBA bytes, got {}", rgba.len()),
        ));
    }

    let raw_row_len = stride
        .checked_add(1)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "scanline length overflow"))?;
    let raw_len = (height as usize)
        .checked_mul(raw_row_len)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "PNG buffer size overflow"))?;

    let num_blocks = raw_len.div_ceil(MAX_DEFLATE_BLOCK);
    let idat_len_usize = num_blocks
        .checked_mul(5)
        .and_then(|hdrs| hdrs.checked_add(raw_len))
        .and_then(|total| total.checked_add(6))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "PNG IDAT size overflow"))?;
    if idat_len_usize > MAX_PNG_CHUNK_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "PNG IDAT chunk exceeds PNG 2 GiB limit",
        ));
    }
    let idat_len = u32::try_from(idat_len_usize).map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("PNG IDAT size exceeds u32: {err}"),
        )
    })?;

    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }

    let file = File::create(path)?;
    let mut out = BufWriter::new(file);

    out.write_all(&PNG_SIGNATURE)?;

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // color type: RGBA
    ihdr[10] = 0; // compression
    ihdr[11] = 0; // filter
    ihdr[12] = 0; // interlace
    write_chunk(&mut out, *b"IHDR", &ihdr)?;

    let mut idat = DeflateStreamWriter::begin(&mut out, raw_len, idat_len)?;
    for row in rgba.chunks_exact(stride) {
        idat.write_bytes(&[0])?;
        idat.write_bytes(row)?;
    }
    idat.finish()?;

    write_chunk(&mut out, *b"IEND", &[])?;
    out.flush()
}

fn write_chunk(out: &mut impl Write, kind: [u8; 4], data: &[u8]) -> io::Result<()> {
    let chunk_len = u32::try_from(data.len()).map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("PNG chunk length overflow: {err}"),
        )
    })?;
    out.write_all(&chunk_len.to_be_bytes())?;
    out.write_all(&kind)?;
    out.write_all(data)?;
    let mut crc = ChunkCrc::new(kind);
    crc.update(data);
    out.write_all(&crc.finish().to_be_bytes())
}

#[cfg(any(debug_assertions, feature = "screenshot-harness"))]
pub struct ScreenshotSession {
    pub out_dir: PathBuf,
    pub step: usize,
    pub had_error: bool,
}

#[cfg(any(debug_assertions, feature = "screenshot-harness"))]
impl ScreenshotSession {
    pub const STEPS: [(
        &'static str,
        crate::ui::SettingsTab,
        crate::config::ThemeMode,
        bool,
    ); 8] = [
        (
            "general_dark",
            crate::ui::SettingsTab::General,
            crate::config::ThemeMode::Dark,
            false,
        ),
        (
            "appearance_dark",
            crate::ui::SettingsTab::Appearance,
            crate::config::ThemeMode::Dark,
            false,
        ),
        (
            "layout_dark",
            crate::ui::SettingsTab::Layout,
            crate::config::ThemeMode::Dark,
            false,
        ),
        (
            "launchers_dark",
            crate::ui::SettingsTab::AppLauncher,
            crate::config::ThemeMode::Dark,
            true,
        ),
        (
            "general_light",
            crate::ui::SettingsTab::General,
            crate::config::ThemeMode::Light,
            false,
        ),
        (
            "appearance_light",
            crate::ui::SettingsTab::Appearance,
            crate::config::ThemeMode::Light,
            false,
        ),
        (
            "layout_light",
            crate::ui::SettingsTab::Layout,
            crate::config::ThemeMode::Light,
            false,
        ),
        (
            "launchers_light",
            crate::ui::SettingsTab::AppLauncher,
            crate::config::ThemeMode::Light,
            true,
        ),
    ];

    pub fn new(out_dir: PathBuf) -> Self {
        Self {
            out_dir,
            step: 0,
            had_error: false,
        }
    }
}

/// Parses `--screenshot-settings <dir>` or `--screenshot-settings=<dir>` from CLI args.
#[cfg(any(debug_assertions, feature = "screenshot-harness"))]
pub fn parse_screenshot_dir<I>(args: I) -> Result<Option<PathBuf>, String>
where
    I: IntoIterator<Item = String>,
{
    let mut iter = args.into_iter().skip(1);
    while let Some(arg) = iter.next() {
        if let Some(inline) = arg.strip_prefix("--screenshot-settings=") {
            let trimmed = inline.trim();
            if trimmed.is_empty() {
                return Err("--screenshot-settings requires a non-empty directory path".to_string());
            }
            return Ok(Some(PathBuf::from(trimmed)));
        }
        if arg == "--screenshot-settings" {
            let next = iter.next();
            return match next {
                Some(val) if !val.trim().is_empty() && !val.starts_with('-') => {
                    Ok(Some(PathBuf::from(val.trim())))
                }
                Some(val) if val.starts_with('-') => Err(format!(
                    "--screenshot-settings expects a directory path, got flag '{val}'"
                )),
                Some(_) => {
                    Err("--screenshot-settings requires a non-empty directory path".to_string())
                }
                None => Ok(Some(PathBuf::from("target/screenshots"))),
            };
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_png_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir()
            .join(format!("xeneon_png_test_{name}_{nanos}"))
            .join("out.png")
    }

    fn read_be_u32(bytes: &[u8]) -> u32 {
        u32::from_be_bytes(bytes[0..4].try_into().expect("4 bytes"))
    }

    #[test]
    fn save_rgba_png_rejects_zero_dimensions_and_length_mismatch() {
        let path = temp_png_path("invalid");
        assert!(save_rgba_png(&path, 0, 10, &[]).is_err());
        assert!(save_rgba_png(&path, 10, 0, &[]).is_err());
        assert!(save_rgba_png(&path, 2, 2, &[0u8; 15]).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn save_rgba_png_writes_valid_chunks_and_multi_block_idat() {
        let path = temp_png_path("valid");
        // 130 x 130 x 4 = 67_600 bytes (> MAX_DEFLATE_BLOCK), exercising 2 DEFLATE stored blocks.
        let width = 130u32;
        let height = 130u32;
        let rgba: Vec<u8> = (0..(width * height * 4) as usize)
            .map(|i| (i % 251) as u8)
            .collect();

        save_rgba_png(&path, width, height, &rgba).expect("PNG write should succeed");
        let bytes = fs::read(&path).expect("PNG file should exist");
        let _ = fs::remove_dir_all(path.parent().expect("parent"));

        assert_eq!(&bytes[..8], &PNG_SIGNATURE);

        // IHDR
        let ihdr_len = read_be_u32(&bytes[8..12]);
        assert_eq!(ihdr_len, 13);
        assert_eq!(&bytes[12..16], b"IHDR");
        assert_eq!(read_be_u32(&bytes[16..20]), width);
        assert_eq!(read_be_u32(&bytes[20..24]), height);
        assert_eq!(bytes[24], 8);
        assert_eq!(bytes[25], 6);

        // Verify IHDR CRC
        let mut ihdr_crc = ChunkCrc::new(*b"IHDR");
        ihdr_crc.update(&bytes[16..29]);
        assert_eq!(read_be_u32(&bytes[29..33]), ihdr_crc.finish());

        // IDAT
        let raw_len = (height as usize) * (1 + (width as usize) * 4);
        let expected_idat_len = 2 + 2 * 5 + raw_len + 4;
        let idat_offset = 33usize;
        assert_eq!(
            read_be_u32(&bytes[idat_offset..idat_offset + 4]) as usize,
            expected_idat_len
        );
        assert_eq!(&bytes[idat_offset + 4..idat_offset + 8], b"IDAT");
        assert_eq!(&bytes[idat_offset + 8..idat_offset + 10], &[0x78, 0x01]);
        // First DEFLATE stored block is non-final (0x00) of length 65_535
        assert_eq!(bytes[idat_offset + 10], 0x00);
        assert_eq!(
            u16::from_le_bytes([bytes[idat_offset + 11], bytes[idat_offset + 12]]),
            MAX_DEFLATE_BLOCK as u16
        );

        let idat_data_end = idat_offset + 8 + expected_idat_len;
        let mut idat_crc = ChunkCrc::new(*b"IDAT");
        idat_crc.update(&bytes[idat_offset + 8..idat_data_end]);
        assert_eq!(
            read_be_u32(&bytes[idat_data_end..idat_data_end + 4]),
            idat_crc.finish()
        );

        // IEND
        let iend_offset = idat_data_end + 4;
        assert_eq!(read_be_u32(&bytes[iend_offset..iend_offset + 4]), 0);
        assert_eq!(&bytes[iend_offset + 4..iend_offset + 8], b"IEND");
        assert_eq!(bytes.len(), iend_offset + 12);
    }

    #[test]
    fn parse_screenshot_dir_validates_flags_and_inline_paths() {
        assert_eq!(parse_screenshot_dir(["app".into()]).unwrap(), None);
        assert_eq!(
            parse_screenshot_dir(["app".into(), "--screenshot-settings".into()]).unwrap(),
            Some(PathBuf::from("target/screenshots"))
        );
        assert_eq!(
            parse_screenshot_dir(["app".into(), "--screenshot-settings=out_shots".into(),])
                .unwrap(),
            Some(PathBuf::from("out_shots"))
        );
        assert!(parse_screenshot_dir(["app".into(), "--screenshot-settings=".into(),]).is_err());
        assert!(
            parse_screenshot_dir([
                "app".into(),
                "--screenshot-settings".into(),
                "--other-flag".into(),
            ])
            .is_err()
        );
    }
}
