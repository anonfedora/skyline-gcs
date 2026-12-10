//! ArduPilot terrain protocol. The vehicle sends TERRAIN_REQUEST for a grid whose south-west
//! corner is (lat, lon), with `grid_spacing` metres and a 56-bit mask; each set bit is a 4×4
//! block in a 7 (north) × 8 (east) arrangement. We answer each bit with one TERRAIN_DATA.
//! Matches AP_Terrain (TERRAIN_GRID_BLOCK_MUL_X = 7, MUL_Y = 8) and MAVProxy's terrain module.

use core_link::session::TerrainResponder;
use core_proto::MavMessage;
use core_proto::dialect::*;
use core_proto::geo::LatLon;

use crate::TerrainSet;

const BLOCK_MUL_Y: u8 = 8;
const MAVLINK_SIZE: u8 = 4;

pub struct ArduPilotTerrain {
    pub set: TerrainSet,
    /// Upper bound per request to avoid flooding a 57600-baud radio.
    pub max_blocks_per_request: usize,
}

impl ArduPilotTerrain {
    pub fn new(set: TerrainSet) -> Self {
        Self { set, max_blocks_per_request: 8 }
    }

    pub fn block(&self, req: &TERRAIN_REQUEST_DATA, gridbit: u8) -> Option<MavMessage> {
        let sw = LatLon::from_e7(req.lat, req.lon);
        let idx_x = (gridbit / BLOCK_MUL_Y) * MAVLINK_SIZE; // north
        let idx_y = (gridbit % BLOCK_MUL_Y) * MAVLINK_SIZE; // east
        let s = req.grid_spacing as f64;
        let mut data = [0i16; 16];
        for i in 0..4u8 {
            for j in 0..4u8 {
                let p = sw.offset((idx_x + i) as f64 * s, (idx_y + j) as f64 * s);
                data[(i * 4 + j) as usize] = self.set.elevation(&p)?.round() as i16;
            }
        }
        Some(MavMessage::TERRAIN_DATA(TERRAIN_DATA_DATA { lat: req.lat, lon: req.lon, grid_spacing: req.grid_spacing, data, gridbit }))
    }
}

impl TerrainResponder for ArduPilotTerrain {
    fn on_request(&mut self, req: &TERRAIN_REQUEST_DATA) -> Vec<MavMessage> {
        (0..56u8).filter(|b| req.mask & (1u64 << b) != 0).filter_map(|b| self.block(req, b)).take(self.max_blocks_per_request).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tile::synthetic;

    #[test]
    fn answers_mask_bits_with_correct_layout() {
        let set = TerrainSet::new();
        set.insert(synthetic(9, 7, 600));
        let mut ap = ArduPilotTerrain::new(set.clone());
        let sw = LatLon::new(9.4, 7.4);
        let req = TERRAIN_REQUEST_DATA { mask: 0b1 | (1 << 9), lat: sw.lat_e7(), lon: sw.lon_e7(), grid_spacing: 100 };
        let out = ap.on_request(&req);
        assert_eq!(out.len(), 2);
        let MavMessage::TERRAIN_DATA(d) = &out[1] else { panic!() };
        assert_eq!(d.gridbit, 9);
        // gridbit 9 -> idx_x 4 (north), idx_y 4 (east); data[0] at (4*100 m N, 4*100 m E)
        let expect = set.elevation(&sw.offset(400.0, 400.0)).unwrap().round() as i16;
        assert_eq!(d.data[0], expect);
        // east neighbour (j=1) is higher on an east-rising plane
        assert!(d.data[1] >= d.data[0]);
    }
}
