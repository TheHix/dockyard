//! Deterministic RGB fixtures for the Finder review. Keep two distinct originals.
use dockyard_core::Problem;
pub fn image(seed: u8) -> Result<Vec<u8>, Problem> {
    let mut pixels = Vec::with_capacity(96 * 64 * 3);
    for y in 0..64i32 {
        for x in 0..96i32 {
            let offset = i32::from(seed);
            let horizon = 39 + ((x + offset) % 13) / 7;
            let sun = (x - 15 - (offset * 7) % 65).pow(2) + (y - 18).pow(2) < 72;
            let color = if sun {
                [255, 241, 185]
            } else if y >= horizon {
                let light = ((x / 8 + y * 3 + offset) % 7) as u8;
                [24 + light * 4, 87 + light * 8, 145 + light * 7]
            } else if y > 17 + ((x + offset * 2) % 60 - 30).abs() / 2 {
                [60, 85, 112 + seed * 3]
            } else {
                [100 + y as u8 * 3, 146 + y as u8 * 2, 220 - seed * 3]
            };
            pixels.extend_from_slice(&color);
        }
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 96, 64);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|_| Problem::Io)?;
        writer.write_image_data(&pixels).map_err(|_| Problem::Io)?;
        writer.finish().map_err(|_| Problem::Io)?;
    }
    Ok(bytes)
}
pub fn name(index: u8) -> String {
    format!("photo-{index:02}.png")
}
