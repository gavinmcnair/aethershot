//! Reading and writing images. Screenshots are opaque, so what is written has no alpha.

use tiny_skia::{Pixmap, PremultipliedColorU8};

/// The pixels of a PNG file
pub fn decode_png(bytes: &[u8]) -> Result<Pixmap, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| format!("The image cannot be read: {e}"))?;
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).map_err(|e| format!("The image cannot be read: {e}"))?;
    let channels = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Grayscale => 1,
        png::ColorType::Indexed => return Err("The image uses a palette that cannot be read".into()),
    };
    let mut pixmap = Pixmap::new(info.width, info.height).ok_or("The image has no size")?;
    for (pixel, source) in pixmap.pixels_mut().iter_mut().zip(buffer.chunks_exact(channels)) {
        let (r, g, b, a) = match channels {
            4 => (source[0], source[1], source[2], source[3]),
            3 => (source[0], source[1], source[2], 255),
            2 => (source[0], source[0], source[0], source[1]),
            _ => (source[0], source[0], source[0], 255),
        };
        let premultiply = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        *pixel = PremultipliedColorU8::from_rgba(premultiply(r), premultiply(g), premultiply(b), a).expect("premultiplied");
    }
    Ok(pixmap)
}

fn rgb_bytes(pixmap: &Pixmap) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(pixmap.pixels().len() * 3);
    for pixel in pixmap.pixels() {
        rgb.extend_from_slice(&[pixel.red(), pixel.green(), pixel.blue()]);
    }
    rgb
}

pub fn encode_png(pixmap: &Pixmap) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, pixmap.width(), pixmap.height());
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    // a screenshot is saved more often than it is looked at, so favour speed
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&rgb_bytes(pixmap)).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

pub fn encode_jpeg(pixmap: &Pixmap, quality: u8) -> Result<Vec<u8>, String> {
    let (w, h) = (u16::try_from(pixmap.width()), u16::try_from(pixmap.height()));
    let (Ok(w), Ok(h)) = (w, h) else { return Err("The image is too large for JPEG; use PNG".into()) };
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, quality.clamp(1, 100))
        .encode(&rgb_bytes(pixmap), w, h, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Pixmap {
        let mut pixmap = Pixmap::new(5, 3).unwrap();
        for (i, pixel) in pixmap.pixels_mut().iter_mut().enumerate() {
            *pixel = PremultipliedColorU8::from_rgba(i as u8 * 10, 200, 255 - i as u8, 255).unwrap();
        }
        pixmap
    }

    #[test]
    fn png_round_trips() {
        let image = sample();
        let back = decode_png(&encode_png(&image).unwrap()).unwrap();
        assert_eq!((back.width(), back.height()), (5, 3));
        assert_eq!(back.data(), image.data());
    }

    #[test]
    fn jpeg_is_a_jpeg() {
        let bytes = encode_jpeg(&sample(), 85).unwrap();
        assert_eq!(&bytes[..2], [0xFF, 0xD8]);
    }

    #[test]
    fn refuses_what_is_not_an_image() {
        assert!(decode_png(b"not a png").is_err());
    }

    #[test]
    fn reads_transparency() {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&[200, 100, 50, 128]).unwrap();
        let pixel = decode_png(&out).unwrap().pixels()[0];
        assert_eq!((pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()), (100, 50, 25, 128));
    }
}
