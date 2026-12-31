//! Decode the first frame from the checked file handle, at display size.
use super::local;
use std::{io::{Read, Seek}, path::Path, ptr, os::windows::io::AsRawHandle};
use windows::Win32::{Graphics::Imaging::*, System::Com::*};

pub(super) const BUDGET: usize = 1_200_000;
/// `width` and `height` are its place in the document. When the budget is short `data` has fewer pixels, `size`.
pub(crate) struct Pixels {
    pub width: i32,
    pub height: i32,
    pub size: (i32, i32),
    pub data: Vec<u8>,
}
struct Apartment;
impl Drop for Apartment { fn drop(&mut self) { unsafe { CoFreeUnusedLibraries(); CoUninitialize(); } } }

// Some WIC codecs materialize the full frame before the scaler sees the first
// row. Read their dimensions before opening the decoder, even for a tiny file.
fn fits_frame(header: &[u8; 32], budget: usize) -> bool {
    let b = header;
    let le = |i| u16::from_le_bytes([b[i], b[i + 1]]) as u64;
    let wide = |i| le(i) + ((b[i + 2] as u64) << 16);
    let (w, h) = if b.starts_with(b"\x89PNG\r\n\x1a\n") && b[28] != 0 {
        let be = |i| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as u64;
        (be(16), be(20))
    } else if b.starts_with(b"RIFF") && &b[8..12] == b"WEBP" {
        match &b[12..16] {
            b"VP8 " => (le(26) & 0x3fff, le(28) & 0x3fff),
            b"VP8L" => (1 + (le(21) & 0x3fff), 1 + ((wide(22) >> 6) & 0x3fff)),
            b"VP8X" => (1 + wide(24), 1 + wide(27)),
            _ => return false,
        }
    } else { return true };
    w > 0 && h > 0 && w * h <= (budget / 4) as u64
}

pub(super) fn load(root: &Path, file: &Path, link: &str, width: i32, budget: usize, bg: u32) -> Option<Pixels> {
    let path = local::resolve(root, file, link)?;
    let format = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => GUID_ContainerFormatPng,
        "jpg" | "jpeg" => GUID_ContainerFormatJpeg,
        "gif" => GUID_ContainerFormatGif,
        "webp" => GUID_ContainerFormatWebp,
        _ => return None,
    };
    let mut input = crate::menu::assets::open_local(&path, 8 * 1024 * 1024)?;
    let mut header = [0; 32];
    input.read_exact(&mut header).ok()?;
    if !fits_frame(&header, budget) { return None; }
    input.rewind().ok()?;
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let _apartment = Apartment;
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = f.CreateDecoderFromFileHandle(input.as_raw_handle() as usize, ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        if decoder.GetContainerFormat().ok()? != format { return None; }
        let frame = decoder.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || w.max(h) > 16384 || w as u64 * h as u64 > 32_000_000 { return None; }
        let shown = (width as f64 / w as f64).min(1.0);
        let place = (((w as f64 * shown) as i32).max(1), ((h as f64 * shown) as i32).max(1));
        let factor = shown.min((budget as f64 / (3.05 * w as f64 * h as f64)).sqrt());
        let (w, h) = (((w as f64 * factor) as u32).max(1), ((h as f64 * factor) as u32).max(1));
        let stride = (w as usize * 3 + 3) & !3;
        let size = stride * h as usize;
        if size > budget { return None; }
        let scaler = f.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, w, h, WICBitmapInterpolationModeLinear).ok()?;
        let converter = f.CreateFormatConverter().ok()?;
        converter.Initialize(&scaler, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut data = vec![0; size];
        let mut row = vec![0; w as usize * 4];
        let [red, green, blue, _] = bg.to_le_bytes();
        for y in 0..h {
            let rect = WICRect { X: 0, Y: y as i32, Width: w as i32, Height: 1 };
            converter.CopyPixels(&rect, w * 4, &mut row).ok()?;
            let dst = &mut data[y as usize * stride..y as usize * stride + w as usize * 3];
            for (src, out) in row.chunks_exact(4).zip(dst.chunks_exact_mut(3)) {
                let a = src[3] as u16;
                for ((&c, back), d) in src[..3].iter().zip([blue, green, red]).zip(out) {
                    *d = ((c as u16 * a + back as u16 * (255 - a)) / 255) as u8;
                }
            }
        }
        drop((row, converter, scaler, frame, decoder, f));
        Some(Pixels { width: place.0, height: place.1, size: (w as i32, h as i32), data })
    }
}

#[test]
fn large_non_streaming_images_fall_back_to_alt_text_before_wic() {
    let mut png = [0; 32];
    png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    png[16..20].copy_from_slice(&6000u32.to_be_bytes());
    png[20..24].copy_from_slice(&5000u32.to_be_bytes());
    assert!(fits_frame(&png, BUDGET));
    png[28] = 1;
    assert!(!fits_frame(&png, BUDGET));
    let mut webp = [0; 32];
    webp[..4].copy_from_slice(b"RIFF");
    webp[8..16].copy_from_slice(b"WEBPVP8X");
    webp[24..26].copy_from_slice(&5999u16.to_le_bytes());
    webp[27..29].copy_from_slice(&4999u16.to_le_bytes());
    assert!(!fits_frame(&webp, BUDGET));
    webp[24..26].copy_from_slice(&399u16.to_le_bytes());
    webp[27..29].copy_from_slice(&199u16.to_le_bytes());
    assert!(fits_frame(&webp, BUDGET));
    assert!(!fits_frame(&webp, 300_000));
}

#[test]
fn odd_width_png_packs_padded_24bit_bgr_rows() {
    // 1x1 transparent-over-bg and stride check: 3x2 RGB PNG
    let dir = std::env::temp_dir().join(format!("readme-bgr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let md = dir.join("README.md");
    std::fs::write(&md, "![x](odd.png)").unwrap();
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
        let stream = f.CreateStream().unwrap();
        let file_w: Vec<u16> = dir.join("odd.png").to_string_lossy().encode_utf16().chain([0]).collect();
        stream.InitializeFromFilename(windows::core::PCWSTR(file_w.as_ptr()), windows::Win32::Foundation::GENERIC_WRITE.0).unwrap();
        let enc = f.CreateEncoder(&GUID_ContainerFormatPng, ptr::null()).unwrap();
        enc.Initialize(&stream, WICBitmapEncoderNoCache).unwrap();
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, ptr::null_mut()).unwrap();
        let frame = frame.unwrap();
        frame.Initialize(None).unwrap();
        frame.SetSize(3, 2).unwrap();
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut fmt).unwrap();
        let src = [
            10u8, 20, 30, 255,  40, 50, 60, 255,  0, 0, 255, 128,
            1, 2, 3, 0,         9, 8, 7, 255,     5, 5, 5, 255,
        ];
        frame.WritePixels(2, 12, &src).unwrap();
        frame.Commit().unwrap();
        enc.Commit().unwrap();
        drop((frame, enc, stream, f));
        CoUninitialize();
    }
    let p = load(&dir, &md, "odd.png", 300, BUDGET, 0x0040_2010).expect("3x2 png");
    assert_eq!(p.size, (3, 2));
    assert_eq!(p.data.len(), 24); // stride = 12 bytes per row * 2 rows
    assert_eq!(&p.data[..6], &[10, 20, 30, 40, 50, 60]);
    assert_eq!(&p.data[12..15], &[0x40, 0x20, 0x10]); // transparent pixel shows bg COLORREF 0x00BBGGRR -> BGR [0x40, 0x20, 0x10]
    let _ = std::fs::remove_dir_all(&dir);
}
