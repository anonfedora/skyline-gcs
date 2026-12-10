//! Copernicus GLO-30 GeoTIFF → `.skt`. Copernicus COGs are float32, DEFLATE, tiled, with the
//! floating-point predictor; the `tiff` crate decodes all of that. Water/void pixels become NODATA.

use std::io::{Read, Seek};

use tiff::decoder::{Decoder, DecodingResult};

use crate::TerrainError;
use crate::tile::{NODATA, Tile};

pub fn ingest_geotiff<R: Read + Seek>(r: R, sw_lat: i32, sw_lon: i32) -> Result<Tile, TerrainError> {
    let mut dec = Decoder::new(r)?.with_limits(tiff::decoder::Limits::unlimited());
    let (w, h) = dec.dimensions()?;
    let grid: Vec<i16> = match dec.read_image()? {
        DecodingResult::F32(v) => {
            v.iter().map(|&m| if m.is_finite() && m > -1000.0 { m.round().clamp(-500.0, 9000.0) as i16 } else { NODATA }).collect()
        }
        DecodingResult::I16(v) => v,
        DecodingResult::U16(v) => v.into_iter().map(|m| m.min(9000) as i16).collect(),
        _ => return Err(TerrainError::Format("unsupported sample format".into())),
    };
    Ok(Tile::from_grid(sw_lat, sw_lon, w as usize, h as usize, &grid))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use tiff::encoder::{TiffEncoder, colortype};

    #[test]
    fn ingest_float_tiff() {
        let (w, h) = (300u32, 300u32);
        let data: Vec<f32> = (0..w * h).map(|i| 300.0 + (i / w) as f32 * 0.5).collect();
        let mut buf = Cursor::new(Vec::new());
        TiffEncoder::new(&mut buf).unwrap().write_image::<colortype::Gray32Float>(w, h, &data).unwrap();
        buf.set_position(0);
        let t = ingest_geotiff(buf, 9, 7).unwrap();
        assert_eq!(t.width, 300);
        assert_eq!(t.at(0, 0), Some(300));
        assert_eq!(t.at(0, 200), Some(400));
    }
}
