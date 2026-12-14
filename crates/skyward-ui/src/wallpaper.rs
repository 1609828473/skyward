use crate::{Canvas, Rgba};
use anyhow::{Context, Result, bail, ensure};
use jpeg_decoder::PixelFormat;
use std::io::{Cursor, Write};
use std::path::{Component, Path};
use std::sync::Arc;

pub const SOURCE: &str = "/sdcard/Skyward/wallpaper";
pub const MAX_FILE: usize = 24 * 1024 * 1024;
const MAX_PIXELS: u64 = 20_000_000;
const MAX_EDGE: u32 = 8192;
const MAX_SAVED_WIDTH: u32 = 720;
const MAX_SAVED_HEIGHT: u32 = 1600;

#[derive(Clone, Debug, PartialEq)]
pub struct Wallpaper {
    width: u32,
    height: u32,
    pixels: Arc<[u8]>,
}

pub(crate) struct Backdrop {
    source: Wallpaper,
    size: (u32, u32),
    tint: (Rgba, bool),
    pixels: Vec<u8>,
}

pub fn image_name(name: &str) -> bool {
    name.len() <= 255 && !name.chars().any(char::is_control)
        && matches!(Path::new(name).components().next(), Some(Component::Normal(part)) if part == name)
        && Path::new(name).extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
            ["jpg", "jpeg", "png"].iter().any(|kind| ext.eq_ignore_ascii_case(kind))
        })
}

fn check_size(width: u32, height: u32) -> Result<()> {
    ensure!(width > 0 && height > 0 && width <= MAX_EDGE && height <= MAX_EDGE
        && u64::from(width) * u64::from(height) <= MAX_PIXELS, "unsupported wallpaper dimensions {width}×{height}");
    Ok(())
}

impl Wallpaper {
    /// Small bounded image for a gallery cache, preserving the original aspect.
    pub fn thumbnail(&self, edge: u32) -> Self {
        let edge = edge.clamp(1, 192);
        let scale = (edge as f64 / self.width as f64).min(edge as f64 / self.height as f64).min(1.0);
        let width = (self.width as f64 * scale).round().max(1.0) as u32;
        let height = (self.height as f64 * scale).round().max(1.0) as u32;
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            let sy = (u64::from(y) * u64::from(self.height) / u64::from(height)) as usize;
            for x in 0..width {
                let sx = (u64::from(x) * u64::from(self.width) / u64::from(width)) as usize;
                let at = (sy * self.width as usize + sx) * 4;
                pixels.extend_from_slice(&self.pixels[at..at+4]);
            }
        }
        Self { width, height, pixels: pixels.into() }
    }
    /// Draw within a row's square, respecting both held rows and columns.
    pub fn paint_thumbnail(&self, canvas: &mut Canvas, left: u32, top: u32, edge: u32) {
        if edge == 0 { return; }
        let (xs, ys) = cover(self.width, self.height, edge, edge);
        let held = canvas.held();
        let cols = canvas.cols();
        for y in top.max(held.start)..top.saturating_add(edge).min(held.end) {
            for x in left.max(cols.start)..left.saturating_add(edge).min(cols.end) {
                let at = (ys[(y-top) as usize] * self.width as usize + xs[(x-left) as usize]) * 4;
                canvas.blend(x as i32, y as i32, Rgba { r:self.pixels[at], g:self.pixels[at+1], b:self.pixels[at+2], a:self.pixels[at+3] }, 1.0);
            }
        }
    }

    /// Two separable box passes, bounded by the saved wallpaper resolution.
    pub fn blurred(&self, radius: u8) -> Self {
        let radius = usize::from(radius.min(24));
        if radius == 0 { return self.clone(); }
        let (w, h) = (self.width as usize, self.height as usize);
        let mut input = self.pixels.to_vec();
        // Blur premultiplied colours so invisible RGB cannot bleed into edges.
        for pixel in input.as_chunks_mut::<4>().0 {
            let alpha = u32::from(pixel[3]);
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
        let mut output = vec![0; input.len()];
        for horizontal in [true, false] {
            let (lines, length) = if horizontal { (h, w) } else { (w, h) };
            for line in 0..lines {
                let at = |position: usize| if horizontal { (line * w + position) * 4 } else { (position * w + line) * 4 };
                let mut sums = [0u32; 4];
                let mut left = 0;
                let mut right = 0;
                for position in 0..length {
                    let end = position.saturating_add(radius).saturating_add(1).min(length);
                    while right < end {
                        for c in 0..4 { sums[c] += u32::from(input[at(right) + c]); }
                        right += 1;
                    }
                    let start = position.saturating_sub(radius);
                    while left < start {
                        for c in 0..4 { sums[c] -= u32::from(input[at(left) + c]); }
                        left += 1;
                    }
                    let count = (right - left) as u32;
                    for c in 0..4 { output[at(position) + c] = ((sums[c] + count / 2) / count) as u8; }
                }
            }
            std::mem::swap(&mut input, &mut output);
        }
        for pixel in input.as_chunks_mut::<4>().0 {
            let alpha = u32::from(pixel[3]);
            for channel in &mut pixel[..3] {
                *channel = (u32::from(*channel) * 255 + alpha / 2)
                    .checked_div(alpha).unwrap_or(0).min(255) as u8;
            }
        }
        Self { width: self.width, height: self.height, pixels: input.into() }
    }


    /// Draw a bounded preview without changing the theme or the selected wallpaper.
    pub fn paint_preview(&self, canvas: &mut Canvas, top: u32, height: u32) {
        if height == 0 || canvas.w == 0 { return; }
        let held = canvas.held();
        let (xs, ys) = cover(self.width, self.height, canvas.w, height);
        for y in top.max(held.start)..top.saturating_add(height).min(held.end) {
            let sy = ys[(y - top) as usize];
            canvas.paint_row(y, |x| {
                let at = (sy * self.width as usize + xs[x]) * 4;
                let alpha = u32::from(self.pixels[at + 3]);
                let channel = |value: u8| ((u32::from(value) * alpha + 127) / 255) as u8;
                Rgba::rgb(channel(self.pixels[at]), channel(self.pixels[at+1]), channel(self.pixels[at+2]))
            });
        }
    }
    /// Paint only exposed screen rows, leaving composed content untouched.
    pub fn paint_exposed(&self, canvas: &mut Canvas, background: Rgba, overlay: u8, screen_height: u32, start: u32, end: u32) {
        if canvas.w == 0 || screen_height == 0 { return; }
        let (xs, ys) = cover(self.width, self.height, canvas.w, screen_height);
        let held = canvas.held();
        let mask = u32::from(overlay.min(100)) * 255 / 100;
        for y in start.max(held.start)..end.min(held.end) {
            let sy = ys[y.min(screen_height - 1) as usize];
            canvas.paint_row(y, |x| {
                let at = (sy * self.width as usize + xs[x]) * 4;
                let visible = u32::from(self.pixels[at+3]) * (255-mask) / 255;
                let mix = |v: u8, b: u8| ((u32::from(v)*visible + u32::from(b)*(255-visible)+127)/255) as u8;
                Rgba::rgb(mix(self.pixels[at],background.r), mix(self.pixels[at+1],background.g), mix(self.pixels[at+2],background.b))
            });
        }
    }
    /// Paint wallpaper before cards and foreground; scrolling repeats screen coordinates.
    pub fn paint_page(&self, canvas: &mut Canvas, background: Rgba, overlay: u8, screen_height: u32) {
        let width = canvas.w;
        if width == 0 || screen_height == 0 { return; }
        let (xs, ys) = cover(self.width, self.height, width, screen_height);
        let held = canvas.held();
        let alpha = u32::from(overlay.min(100)) * 255 / 100;
        for y in held {
            let sy = ys[y.min(screen_height - 1) as usize];
            canvas.paint_row(y, |x| {
                let at = (sy * self.width as usize + xs[x]) * 4;
                let visible = u32::from(self.pixels[at + 3]) * (255 - alpha) / 255;
                let mix = |value: u8, tint: u8| ((u32::from(value) * visible + u32::from(tint) * (255 - visible) + 127) / 255) as u8;
                Rgba::rgb(mix(self.pixels[at], background.r), mix(self.pixels[at+1], background.g), mix(self.pixels[at+2], background.b))
            });
        }
    }

    pub fn paint_background(&self, canvas: &mut Canvas, background: Rgba, dark: bool) {
        let mut backdrop = None;
        let back = Backdrop::get(&mut backdrop, self, canvas, background, dark);
        let expected = [background.r, background.g, background.b, background.a];
        for (pixel, image) in canvas.data.as_chunks_mut::<4>().0.iter_mut().zip(back.pixels.as_chunks::<4>().0) {
            if *pixel == expected { pixel.copy_from_slice(image); }
        }
    }

    pub fn decode(bytes: &[u8], screen: (u32, u32)) -> Result<Self> {
        ensure!(bytes.len() <= MAX_FILE, "wallpaper file is too large");
        ensure!(screen.0 > 0 && screen.1 > 0, "invalid screen size");
        let image = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            let mut decoder = png::Decoder::new(Cursor::new(bytes));
            decoder.set_transformations(png::Transformations::normalize_to_color8());
            decoder.set_limits(png::Limits { bytes: 16 * 1024 * 1024 });
            let mut reader = decoder.read_info().context("read PNG header")?;
            let (width, height) = reader.info().size();
            check_size(width, height)?;
            let mut pixels = vec![0; reader.output_buffer_size()];
            let frame = reader.next_frame(&mut pixels).context("decode PNG")?;
            let channels = match frame.color_type {
                png::ColorType::Grayscale => 1,
                png::ColorType::GrayscaleAlpha => 2,
                png::ColorType::Rgb => 3,
                png::ColorType::Rgba => 4,
                png::ColorType::Indexed => bail!("PNG palette was not expanded"),
            };
            (frame.width, frame.height, pixels, channels, false)
        } else if bytes.starts_with(b"\xff\xd8") {
            let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(bytes));
            decoder.set_max_decoding_buffer_size(MAX_PIXELS as usize * 4);
            decoder.read_info().context("read JPEG header")?;
            let info = decoder.info().context("missing JPEG dimensions")?;
            check_size(info.width.into(), info.height.into())?;
            let (width, height) = decoder.scale(screen.0.min(MAX_SAVED_WIDTH) as u16, screen.1.min(MAX_SAVED_HEIGHT) as u16)?;
            let pixels = decoder.decode().context("decode JPEG")?;
            let decoded = decoder.info().context("missing decoded JPEG information")?;
            ensure!(decoded.width == width && decoded.height == height, "JPEG dimensions changed during decoding");
            match decoded.pixel_format {
                PixelFormat::L8 => (width.into(), height.into(), pixels, 1, false),
                PixelFormat::RGB24 => (width.into(), height.into(), pixels, 3, false),
                PixelFormat::CMYK32 => (width.into(), height.into(), pixels, 4, true),
                PixelFormat::L16 => bail!("16-bit JPEG wallpapers are not supported"),
            }
        } else {
            bail!("not a JPEG or PNG image");
        };

        let (source_width, source_height, bytes, channels, cmyk) = image;
        ensure!(bytes.len() >= source_width as usize * source_height as usize * channels, "incomplete wallpaper pixels");
        let scale = (MAX_SAVED_WIDTH as f64 / screen.0 as f64)
            .min(MAX_SAVED_HEIGHT as f64 / screen.1 as f64).min(1.0);
        let (width, height) = ((screen.0 as f64 * scale).round().max(1.0) as u32,
            (screen.1 as f64 * scale).round().max(1.0) as u32);
        let (xs, ys) = cover(source_width, source_height, width, height);
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for y in ys {
            for &x in &xs {
                let start = (y * source_width as usize + x) * channels;
                let sample = &bytes[start..start + channels];
                let rgba = match sample {
                    [grey] => [*grey, *grey, *grey, 255],
                    [grey, alpha] => [*grey, *grey, *grey, *alpha],
                    [red, green, blue] => [*red, *green, *blue, 255],
                    [cyan, magenta, yellow, black] if cmyk => {
                        let rgb = |ink: u8| ((255 - u16::from(ink)) * (255 - u16::from(*black)) / 255) as u8;
                        [rgb(*cyan), rgb(*magenta), rgb(*yellow), 255]
                    }
                    [red, green, blue, alpha] => [*red, *green, *blue, *alpha],
                    _ => unreachable!(),
                };
                pixels.extend_from_slice(&rgba);
            }
        }
        Ok(Self { width, height, pixels: pixels.into() })
    }

    pub fn write_png(&self, output: impl Write) -> Result<()> {
        let mut encoder = png::Encoder::new(output, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&self.pixels)?;
        writer.finish()?;
        Ok(())
    }

    pub fn write_saved(&self, name: &str, mut output: impl Write) -> Result<()> {
        ensure!(image_name(name), "invalid wallpaper name");
        output.write_all(&[name.len() as u8])?;
        output.write_all(name.as_bytes())?;
        self.write_png(output)
    }

    pub fn read_saved(bytes: &[u8], screen: (u32, u32)) -> Result<(String, Self)> {
        let length = usize::from(*bytes.first().context("missing wallpaper name")?);
        let name = std::str::from_utf8(bytes.get(1..=length).context("incomplete wallpaper name")?)?;
        ensure!(image_name(name), "invalid saved wallpaper name");
        Ok((name.to_owned(), Self::decode(&bytes[length + 1..], screen)?))
    }
}

impl Backdrop {
    pub(crate) fn get<'cache>(cache: &'cache mut Option<Self>, source: &Wallpaper, canvas: &Canvas, background: Rgba, dark: bool) -> &'cache Self {
        let size = (canvas.w, canvas.h);
        let tint = (background.with_alpha(255), dark);
        if cache.as_ref().is_none_or(|old| old.size != size || old.tint != tint || !Arc::ptr_eq(&old.source.pixels, &source.pixels)) {
            let mut pixels = cache.take().map_or_else(Vec::new, |old| old.pixels);
            Self::prepare(&mut pixels, source, size, tint);
            *cache = Some(Self { source: source.clone(), size, tint, pixels });
        }
        cache.as_ref().expect("the wallpaper backdrop is prepared")
    }

    fn prepare(pixels: &mut Vec<u8>, source: &Wallpaper, size: (u32, u32), (background, dark): (Rgba, bool)) {
        let (xs, ys) = cover(source.width, source.height, size.0, size.1);
        let base = [background.r, background.g, background.b, 255];
        let strength = if dark { 115 } else { 100 };
        let stride = size.0 as usize * 4;
        pixels.resize(stride * size.1 as usize, 0);
        let mut previous = None;
        for (row, source_y) in ys.into_iter().enumerate() {
            let start = row * stride;
            if previous == Some(source_y) {
                pixels.copy_within(start - stride..start, start);
                continue;
            }
            previous = Some(source_y);
            let samples = &source.pixels.as_chunks::<4>().0[source_y * source.width as usize..];
            let row = pixels[start..start + stride].as_chunks_mut::<4>().0;
            for (pixel, &source_x) in row.iter_mut().zip(&xs) {
                let image = samples[source_x];
                let alpha = (u32::from(image[3]) * strength + 127) / 255;
                *pixel = flatten(image, base, alpha);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn paint(&self, canvas: &mut Canvas) {
        self.paint_rows(canvas, 0..canvas.h);
    }

    #[cfg(test)]
    pub(crate) fn paint_rows(&self, canvas: &mut Canvas, rows: std::ops::Range<u32>) {
        debug_assert!(canvas.whole() && self.size == (canvas.w, canvas.h));
        let stride = canvas.w as usize * 4;
        let range = rows.start.min(canvas.h) as usize * stride..rows.end.min(canvas.h) as usize * stride;
        if range.is_empty() {
            return;
        }
        let panel = canvas.data[range.clone()].as_chunks_mut::<4>().0;
        let backdrop = self.pixels[range].as_chunks::<4>().0;
        for (pixel, &back) in panel.iter_mut().zip(backdrop) {
            match pixel[3] {
                0 => *pixel = back,
                255 => (),
                alpha => *pixel = flatten(*pixel, back, alpha.into()),
            }
        }
    }
}

#[inline]
fn flatten(surface: [u8; 4], backdrop: [u8; 4], alpha: u32) -> [u8; 4] {
    const LANES: u32 = 0x00ff_00ff;
    let surface = u32::from_le_bytes(surface);
    let backdrop = u32::from_le_bytes(backdrop);
    let mix = |front, back| {
        let sum: u32 = front * alpha + back * (255 - alpha) + 0x0080_0080;
        ((sum + ((sum >> 8) & LANES)) >> 8) & LANES
    };
    let red_blue = mix(surface & LANES, backdrop & LANES);
    let green = mix((surface >> 8) & 0xff, (backdrop >> 8) & 0xff) & 0xff;
    (red_blue | (green << 8) | 0xff00_0000).to_le_bytes()
}

fn cover(width: u32, height: u32, into_width: u32, into_height: u32) -> (Vec<usize>, Vec<usize>) {
    let scale = (into_width as f64 / width as f64).max(into_height as f64 / height as f64);
    let axis = |input: u32, output: u32| {
        let start = (input as f64 - output as f64 / scale) * 0.5;
        (0..output).map(|at| ((start + (at as f64 + 0.5) / scale) as usize).min(input as usize - 1)).collect()
    };
    (axis(width, into_width), axis(height, into_height))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_uses_center_crop_instead_of_stretching() {
        let source = Wallpaper { width: 4, height: 1,
            pixels: Arc::from([255,0,0,255, 0,255,0,255, 0,0,255,255, 255,255,255,255]) };
        let mut canvas = Canvas::new(2, 2);
        source.paint_preview(&mut canvas, 0, 2);
        assert_eq!(&canvas.data[..8], &[0,255,0,255,0,0,255,255]);
        assert_eq!(&canvas.data[8..16], &canvas.data[..8]);
    }
    #[test]
    fn transparent_pixels_blend_to_the_theme_instead_of_black_halos() {
        let source = Wallpaper { width: 2, height: 1, pixels: Arc::from([255,0,0,255, 0,0,255,0]) };
        let mut canvas = Canvas::new(2, 1);
        let background = Rgba::rgb(200, 210, 220);
        source.paint_page(&mut canvas, background, 0, 1);
        assert_eq!(&canvas.data[4..8], &[200, 210, 220, 255]);
        assert_eq!(&canvas.data[..4], &[255, 0, 0, 255]);
    }
    #[test]
    fn invisible_blue_does_not_bleed_into_blurred_red() {
        let source = Wallpaper { width: 2, height: 1,
            pixels: Arc::from([255,0,0,255, 0,0,255,0]) };
        let blurred = source.blurred(1);
        for pixel in blurred.pixels.as_chunks::<4>().0 {
            assert_eq!(&pixel[..3], &[255, 0, 0]);
            assert!(pixel[3] > 0 && pixel[3] < 255);
        }
    }
    #[test]
    fn blur_zero_and_constant_image_preserve_pixels() {
        let source = Wallpaper { width: 3, height: 2, pixels: Arc::from([40, 80, 120, 255].repeat(6)) };
        assert_eq!(source.blurred(0), source);
        assert_eq!(source.blurred(24), source);
    }
    #[test]
    fn blur_spreads_a_bright_pixel_without_changing_size() {
        let source = Wallpaper { width: 3, height: 1, pixels: Arc::from([0,0,0,255,255,255,255,255,0,0,0,255]) };
        let blurred = source.blurred(1);
        assert_eq!((blurred.width, blurred.height), (3, 1));
        assert!(blurred.pixels[0] > 0);
        assert!(blurred.pixels[4] < 255);
        assert_eq!(source.pixels[0], 0);
    }

    #[test]
    fn source_accepts_only_image_basenames() {
        assert!(image_name("山水.JpEg"));
        assert!(image_name("paper.png"));
        for bad in ["../paper.png", "/paper.png", "dir/paper.jpg", "paper.webp", "paper\n.png"] {
            assert!(!image_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn png_round_trip_keeps_alpha_and_theme_masks_leave_foreground_intact() {
        let original = Wallpaper { width: 2, height: 1, pixels: Arc::from([220, 0, 0, 255, 220, 0, 0, 0]) };
        let mut png = Vec::new();
        original.write_png(&mut png).unwrap();
        let wallpaper = Wallpaper::decode(&png, (4, 2)).unwrap();
        assert!(Wallpaper::decode(&png[..12], (4, 2)).is_err());
        for (background, dark) in [(Rgba::rgb(243, 243, 243), false), (Rgba::rgb(0, 0, 0), true)] {
            let mut canvas = Canvas::new(4, 2);
            canvas.clear(background.with_alpha(0));
            let foreground = Rgba::rgb(13, 151, 61);
            canvas.fill_rect(1.0, 0.0, 1.0, 1.0, foreground);
            let previous = canvas.data.clone();
            Backdrop::get(&mut None, &wallpaper, &canvas, background, dark).paint(&mut canvas);
            assert_ne!(canvas.data[..4], previous[..4]);
            assert_eq!(canvas.data[4..8], previous[4..8]);
            assert_eq!(canvas.data[8..16], [background.r, background.g, background.b, 255].repeat(2));
        }
    }

    #[test]
    fn background_replacement_keeps_opaque_cards() {
        let wallpaper = Wallpaper { width: 2, height: 1, pixels: Arc::from([200, 140, 220, 255].repeat(2)) };
        let bg = Rgba::rgb(243, 243, 243);
        let card = Rgba::rgb(255, 255, 255);
        let mut canvas = Canvas::filled(2, 1, bg);
        canvas.fill_rect(1.0, 0.0, 1.0, 1.0, card);
        wallpaper.paint_background(&mut canvas, bg, false);
        assert_ne!(&canvas.data[..4], &[bg.r, bg.g, bg.b, bg.a]);
        assert_eq!(&canvas.data[4..8], &[card.r, card.g, card.b, card.a]);
    }

    #[test]
    fn cached_backdrop_matches_the_per_frame_composite() {
        let source = Wallpaper {
            width: 3,
            height: 5,
            pixels: (0..60).map(|index| (index * 41 + 3) as u8).collect(),
        };
        let alternate = Wallpaper { pixels: Arc::from([80; 60]), ..source.clone() };
        let mut cache = None;
        for (paper, dark, background, height) in [
            (&source, false, Rgba::rgb(243, 243, 243), 17),
            (&source, false, Rgba::rgb(243, 243, 243), 17),
            (&source, false, Rgba::rgb(255, 255, 255), 17),
            (&source, true, Rgba::rgb(0, 0, 0), 17),
            (&alternate, true, Rgba::rgb(0, 0, 0), 17),
            (&alternate, true, Rgba::rgb(0, 0, 0), 21),
        ] {
            let width = 23;
            let mut canvas = Canvas::new(width, height);
            for (index, pixel) in canvas.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                *pixel = [12, 231, index as u8, index as u8];
            }
            let mut expected = canvas.data.clone();
            let (xs, ys) = cover(paper.width, paper.height, width, height);
            for y in 2..height as usize - 1 {
                for (x, &source_x) in xs.iter().enumerate() {
                    let start = (ys[y] * paper.width as usize + source_x) * 4;
                    let image = &paper.pixels[start..start + 4];
                    let pixel = &mut expected[(y * width as usize + x) * 4..][..4];
                    let alpha = (u32::from(image[3]) * if dark { 115 } else { 100 } + 127) / 255;
                    let surface_alpha = u32::from(pixel[3]);
                    for (channel, base) in [background.r, background.g, background.b].into_iter().enumerate() {
                        let backdrop = (u32::from(base) * (255 - alpha) + u32::from(image[channel]) * alpha + 127) / 255;
                        pixel[channel] = ((u32::from(pixel[channel]) * surface_alpha + backdrop * (255 - surface_alpha) + 127) / 255) as u8;
                    }
                    pixel[3] = 255;
                }
            }
            Backdrop::get(&mut cache, paper, &canvas, background, dark).paint_rows(&mut canvas, 2..height - 1);
            assert_eq!(canvas.data, expected);
        }
    }

    #[test]
    fn wallpaper_jpeg_import_survives_without_the_source() {
        let source = include_bytes!("../../../assets/hero.jpg");
        let screen = (1080, 2340);
        let wallpaper = Wallpaper::decode(source, screen).unwrap();
        assert!(wallpaper.width <= MAX_SAVED_WIDTH && wallpaper.height <= MAX_SAVED_HEIGHT);
        assert!(wallpaper.pixels.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));
        let mut saved = Vec::new();
        wallpaper.write_saved("山水.JPG", &mut saved).unwrap();
        assert_eq!(Wallpaper::read_saved(&saved, screen).unwrap(), ("山水.JPG".into(), wallpaper));
        assert!(Wallpaper::read_saved(&saved[..4], screen).is_err());
    }
}
