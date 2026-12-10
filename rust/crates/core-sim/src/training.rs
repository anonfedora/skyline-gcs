//! Training mode: guided lessons with objective scoring from ground truth, plus failure drills.
//! Scores are computed in Rust so they are identical on every phone and replayable from logs.

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

use crate::runner::RenderState;
use crate::wind::WindConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lesson {
    Hover,
    Square,
    FigureEight,
    PrecisionLanding,
    RtlInWind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Drill {
    GpsLoss,
    LowBattery,
    LinkLoss,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LessonSpec {
    pub lesson: Lesson,
    pub title: &'static str,
    pub brief: &'static str,
    pub wind: WindConfig,
    pub duration_s: f64,
    pub alt_m: f64,
    pub size_m: f64,
}

pub fn spec(l: Lesson) -> LessonSpec {
    let calm = WindConfig::default();
    match l {
        Lesson::Hover => LessonSpec {
            lesson: l,
            title: "Hover",
            brief: "Take off to 5 m and hold inside the 2 m circle for 30 s.",
            wind: WindConfig { speed_ms: 2.0, from_deg: 90.0, turbulence: 0.1 },
            duration_s: 30.0,
            alt_m: 5.0,
            size_m: 2.0,
        },
        Lesson::Square => LessonSpec {
            lesson: l,
            title: "Box",
            brief: "Fly a 20 m square at 10 m, nose forward, stopping at each corner.",
            wind: calm,
            duration_s: 120.0,
            alt_m: 10.0,
            size_m: 20.0,
        },
        Lesson::FigureEight => LessonSpec {
            lesson: l,
            title: "Figure eight",
            brief: "Fly two 10 m circles as a figure eight at 8 m.",
            wind: calm,
            duration_s: 120.0,
            alt_m: 8.0,
            size_m: 10.0,
        },
        Lesson::PrecisionLanding => LessonSpec {
            lesson: l,
            title: "Precision landing",
            brief: "Land on the pad 15 m north. Touch down gently (<1 m/s).",
            wind: WindConfig { speed_ms: 3.0, from_deg: 270.0, turbulence: 0.15 },
            duration_s: 90.0,
            alt_m: 10.0,
            size_m: 15.0,
        },
        Lesson::RtlInWind => LessonSpec {
            lesson: l,
            title: "RTL in wind",
            brief: "Fly 80 m downwind, trigger RTL and monitor the return.",
            wind: WindConfig { speed_ms: 8.0, from_deg: 0.0, turbulence: 0.25 },
            duration_s: 180.0,
            alt_m: 20.0,
            size_m: 80.0,
        },
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Score {
    pub points: u32,
    pub stars: u8,
    pub details: Vec<String>,
}

/// Streaming evaluator: feed one ground-truth state per physics/render tick.
#[derive(Clone, Debug)]
pub struct Evaluator {
    pub spec: LessonSpec,
    t0: Option<f64>,
    inside_s: f64,
    total_s: f64,
    path_err_sum: f64,
    samples: u64,
    corners_hit: [bool; 4],
    touchdown: Option<(DVec2, f64)>,
    prev: Option<RenderState>,
    max_dist: f64,
    returned: bool,
}

impl Evaluator {
    pub fn new(l: Lesson) -> Self {
        Self {
            spec: spec(l),
            t0: None,
            inside_s: 0.0,
            total_s: 0.0,
            path_err_sum: 0.0,
            samples: 0,
            corners_hit: [false; 4],
            touchdown: None,
            prev: None,
            max_dist: 0.0,
            returned: false,
        }
    }

    pub fn update(&mut self, s: &RenderState) {
        let p = DVec3::from_array(s.pos);
        let up = -p.z;
        let xy = DVec2::new(p.x, p.y);
        let dt = self.prev.map(|q| s.t - q.t).unwrap_or(0.0).max(0.0);
        if self.t0.is_none() && up > 1.0 {
            self.t0 = Some(s.t);
        }
        if self.t0.is_some() {
            self.total_s += dt;
        }
        let a = self.spec.alt_m;
        match self.spec.lesson {
            Lesson::Hover => {
                if up > 1.0 && xy.length() < self.spec.size_m && (up - a).abs() < 1.0 {
                    self.inside_s += dt;
                }
            }
            Lesson::Square => {
                let c = self.spec.size_m;
                let corners = [DVec2::new(c, 0.0), DVec2::new(c, c), DVec2::new(0.0, c), DVec2::ZERO];
                for (i, k) in corners.iter().enumerate() {
                    if (xy - *k).length() < 2.0 && (i == 0 || self.corners_hit[i - 1]) {
                        self.corners_hit[i] = true;
                    }
                }
                let ex = (xy.x.clamp(0.0, c) - xy.x).abs() + (xy.y.clamp(0.0, c) - xy.y).abs();
                let edge = xy.x.min(c - xy.x).abs().min(xy.y.min(c - xy.y).abs());
                self.path_err_sum += ex + edge.min(5.0) + (up - a).abs() * 0.5;
                self.samples += 1;
            }
            Lesson::FigureEight => {
                let r = self.spec.size_m;
                let d1 = (xy - DVec2::new(0.0, r)).length();
                let d2 = (xy - DVec2::new(0.0, -r)).length();
                self.path_err_sum += (d1 - r).abs().min((d2 - r).abs()) + (up - a).abs() * 0.5;
                self.samples += 1;
            }
            Lesson::PrecisionLanding | Lesson::RtlInWind => {
                self.max_dist = self.max_dist.max(xy.length());
                if let Some(prev) = self.prev
                    && -prev.pos[2] > 0.15
                    && up <= 0.05
                    && self.touchdown.is_none()
                    && self.t0.is_some()
                {
                    self.touchdown = Some((xy, prev.vel[2]));
                }
                if self.max_dist > self.spec.size_m * 0.8 && xy.length() < 3.0 {
                    self.returned = true;
                }
            }
        }
        self.prev = Some(*s);
    }

    pub fn score(&self, crashed: bool) -> Score {
        let mut d = vec![];
        let mut pts: f64 = match self.spec.lesson {
            Lesson::Hover => {
                d.push(format!("{:.0} s of {:.0} s inside the circle", self.inside_s, self.spec.duration_s));
                100.0 * (self.inside_s / self.spec.duration_s).min(1.0)
            }
            Lesson::Square | Lesson::FigureEight => {
                let mean = if self.samples > 0 { self.path_err_sum / self.samples as f64 } else { 99.0 };
                d.push(format!("average path error {mean:.1} m"));
                if self.spec.lesson == Lesson::Square {
                    let n = self.corners_hit.iter().filter(|c| **c).count();
                    d.push(format!("{n}/4 corners in order"));
                    (100.0 - mean * 10.0).max(0.0) * n as f64 / 4.0
                } else {
                    (100.0 - mean * 12.0).max(0.0)
                }
            }
            Lesson::PrecisionLanding => match self.touchdown {
                Some((xy, vz)) => {
                    let miss = (xy - DVec2::new(self.spec.size_m, 0.0)).length();
                    d.push(format!("landed {miss:.1} m from the pad at {vz:.1} m/s"));
                    (100.0 - miss * 15.0).max(0.0) * if vz > 1.0 { 0.5 } else { 1.0 }
                }
                None => {
                    d.push("no touchdown".into());
                    0.0
                }
            },
            Lesson::RtlInWind => {
                d.push(format!("flew out {:.0} m", self.max_dist));
                let mut p = if self.returned { 70.0 } else { 0.0 };
                if let Some((xy, _)) = self.touchdown {
                    let miss = xy.length();
                    d.push(format!("landed {miss:.1} m from home"));
                    p += (30.0 - miss * 5.0).max(0.0);
                }
                p
            }
        };
        if crashed {
            d.push("crashed".into());
            pts = 0.0;
        }
        let points = pts.round().clamp(0.0, 100.0) as u32;
        Score {
            points,
            stars: match points {
                90.. => 3,
                70.. => 2,
                40.. => 1,
                _ => 0,
            },
            details: d,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_perfect_vs_drifting() {
        let mut e = Evaluator::new(Lesson::Hover);
        for i in 0..=(30 * 50) {
            e.update(&RenderState { t: i as f64 / 50.0, pos: [0.3, -0.2, -5.0], ..Default::default() });
        }
        let s = e.score(false);
        assert!(s.points >= 99, "{s:?}");
        assert_eq!(e.score(true).points, 0);

        let mut e = Evaluator::new(Lesson::Hover);
        for i in 0..=(30 * 50) {
            e.update(&RenderState { t: i as f64 / 50.0, pos: [i as f64 * 0.01, 0.0, -5.0], ..Default::default() });
        }
        assert!(e.score(false).points < 20);
    }
}
