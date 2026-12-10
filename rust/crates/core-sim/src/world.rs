//! The world around the simulated drone: home, ground height, obstacles (trees, buildings,
//! masts) used for crash detection and for the simulated 360° proximity sensor.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use core_proto::geo::{LatLon, LocalFrame};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Obstacle {
    pub north: f64,
    pub east: f64,
    pub radius_m: f64,
    pub height_m: f64,
    pub kind: ObstacleKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObstacleKind {
    Tree,
    Building,
    Mast,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct World {
    pub home: LatLon,
    pub home_msl_m: f64,
    pub obstacles: Vec<Obstacle>,
    /// Optional heightmap (metres above home) sampled on a regular grid; flat if empty.
    pub height_grid: Vec<f32>,
    pub grid_size: usize,
    pub grid_spacing_m: f64,
    pub proximity_range_m: f64,
}

impl Default for World {
    fn default() -> Self {
        Self {
            home: LatLon::new(9.0579, 7.4951), // Abuja
            home_msl_m: 476.0,
            obstacles: vec![],
            height_grid: vec![],
            grid_size: 0,
            grid_spacing_m: 30.0,
            proximity_range_m: 30.0,
        }
    }
}

impl World {
    pub fn frame(&self) -> LocalFrame {
        LocalFrame::new(self.home)
    }

    /// A small practice field: a tree line, a building and a mast (instanced in the 3D view).
    pub fn training_field() -> Self {
        let mut w = Self::default();
        for i in 0..8 {
            w.obstacles.push(Obstacle {
                north: 60.0,
                east: -40.0 + i as f64 * 10.0,
                radius_m: 3.0,
                height_m: 12.0,
                kind: ObstacleKind::Tree,
            });
        }
        w.obstacles.push(Obstacle { north: -50.0, east: 50.0, radius_m: 10.0, height_m: 9.0, kind: ObstacleKind::Building });
        w.obstacles.push(Obstacle { north: 0.0, east: -80.0, radius_m: 1.0, height_m: 45.0, kind: ObstacleKind::Mast });
        w
    }

    /// Ground height above home (m) at local north/east.
    pub fn ground(&self, n: f64, e: f64) -> f64 {
        if self.grid_size < 2 {
            return 0.0;
        }
        let half = (self.grid_size as f64 - 1.0) * self.grid_spacing_m / 2.0;
        let fx = ((e + half) / self.grid_spacing_m).clamp(0.0, self.grid_size as f64 - 1.001);
        let fy = ((n + half) / self.grid_spacing_m).clamp(0.0, self.grid_size as f64 - 1.001);
        let (x0, y0) = (fx as usize, fy as usize);
        let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
        let g = |x: usize, y: usize| self.height_grid[y * self.grid_size + x] as f64;
        (g(x0, y0) * (1.0 - tx) + g(x0 + 1, y0) * tx) * (1.0 - ty) + (g(x0, y0 + 1) * (1.0 - tx) + g(x0 + 1, y0 + 1) * tx) * ty
    }

    /// Obstacle the vehicle (sphere radius r) is touching, if any.
    pub fn collision(&self, pos: DVec3, r: f64) -> Option<&Obstacle> {
        let up = -pos.z;
        self.obstacles.iter().find(|o| {
            let d = ((pos.x - o.north).powi(2) + (pos.y - o.east).powi(2)).sqrt();
            d < o.radius_m + r && up < self.ground(o.north, o.east) + o.height_m
        })
    }

    /// 72 × 5° proximity sectors in cm (u16::MAX = nothing in range), body-yaw relative like a
    /// real 360° lidar (sector 0 = vehicle nose).
    pub fn proximity(&self, pos: DVec3, yaw: f64, out: &mut [u16; 72]) {
        out.fill(u16::MAX);
        let up = -pos.z;
        for o in &self.obstacles {
            if up > self.ground(o.north, o.east) + o.height_m + 1.0 {
                continue;
            }
            let (dn, de) = (o.north - pos.x, o.east - pos.y);
            let dist = (dn * dn + de * de).sqrt() - o.radius_m;
            if dist > self.proximity_range_m {
                continue;
            }
            let half_ang = (o.radius_m / (dist + o.radius_m).max(0.1)).atan();
            let bearing = de.atan2(dn) - yaw;
            let cm = (dist.max(0.2) * 100.0) as u16;
            let steps = (half_ang.to_degrees() / 5.0).ceil() as i32;
            let center = (bearing.to_degrees().rem_euclid(360.0) / 5.0).round() as i32;
            for k in -steps..=steps {
                let s = (center + k).rem_euclid(72) as usize;
                out[s] = out[s].min(cm);
            }
        }
    }
}
