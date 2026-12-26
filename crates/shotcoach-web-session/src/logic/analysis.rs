use super::ball::{BallCandidate, BallDetector, BallDetectorOptions};
use super::detection::{DetectedShot, LiveShotTracker, LiveShotTrackerOptions};
use super::guidance::{HoopBox, RgbaFrame, RimEllipse};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnalysisCrop {
    pub x0: f64,
    pub width: f64,
}

pub fn crop_around_rim(rim: &RimEllipse, width: f64) -> AnalysisCrop {
    let x0 = (rim.cx - 0.5).max(0.0).min(1.0 - width);
    AnalysisCrop { x0, width }
}

pub fn remap_candidates(candidates: &[BallCandidate], crop: &AnalysisCrop) -> Vec<BallCandidate> {
    candidates
        .iter()
        .map(|c| BallCandidate {
            x: crop.x0 + c.x * crop.width,
            y: c.y,
            area: c.area,
        })
        .collect()
}

pub fn rim_from_crop_hoop(box_: &HoopBox, crop: &AnalysisCrop) -> Option<RimEllipse> {
    let rim = box_.rim?;
    Some(RimEllipse {
        cx: crop.x0 + rim.cx * crop.width,
        cy: rim.cy,
        rx: rim.rx * crop.width,
        ry: rim.ry,
    })
}

pub struct LiveShotAnalysis {
    detector: BallDetector,
    tracker: LiveShotTracker,
    crop: Option<AnalysisCrop>,
}

impl LiveShotAnalysis {
    pub fn new(
        rim: RimEllipse,
        detector_options: BallDetectorOptions,
        tracker_options: LiveShotTrackerOptions,
        crop: Option<AnalysisCrop>,
    ) -> Self {
        LiveShotAnalysis {
            detector: BallDetector::new(detector_options),
            tracker: LiveShotTracker::new(rim, tracker_options),
            crop,
        }
    }

    pub fn last_frame_occluded(&self) -> bool {
        self.detector.last_frame_occluded
    }

    pub fn push_frame(&mut self, frame: &RgbaFrame, t_ms: f64) -> Option<DetectedShot> {
        let detected = self.detector.detect(frame);
        let candidates = match &self.crop {
            Some(crop) => remap_candidates(&detected, crop),
            None => detected,
        };
        self.tracker.update(&candidates, t_ms)
    }
}
