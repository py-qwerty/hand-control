//! Detección de manos: 21 articulaciones por mano.

use objc2::rc::{Retained, autoreleasepool};
use objc2_vision::*;

use crate::{Frame, Point, request::perform};

/// En el orden de [`Joint::ALL`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[rustfmt::skip]
pub enum Joint {
    Wrist,
    ThumbCmc, ThumbMp, ThumbIp, ThumbTip,
    IndexMcp, IndexPip, IndexDip, IndexTip,
    MiddleMcp, MiddlePip, MiddleDip, MiddleTip,
    RingMcp, RingPip, RingDip, RingTip,
    LittleMcp, LittlePip, LittleDip, LittleTip,
}

impl Joint {
    #[rustfmt::skip]
    pub const ALL: [Self; 21] = [
        Self::Wrist,
        Self::ThumbCmc, Self::ThumbMp, Self::ThumbIp, Self::ThumbTip,
        Self::IndexMcp, Self::IndexPip, Self::IndexDip, Self::IndexTip,
        Self::MiddleMcp, Self::MiddlePip, Self::MiddleDip, Self::MiddleTip,
        Self::RingMcp, Self::RingPip, Self::RingDip, Self::RingTip,
        Self::LittleMcp, Self::LittlePip, Self::LittleDip, Self::LittleTip,
    ];
}

/// Pares de articulaciones que forman el esqueleto.
#[rustfmt::skip]
pub const BONES: [(Joint, Joint); 20] = {
    use Joint::*;
    [
        (Wrist, ThumbCmc), (ThumbCmc, ThumbMp), (ThumbMp, ThumbIp), (ThumbIp, ThumbTip),
        (Wrist, IndexMcp), (IndexMcp, IndexPip), (IndexPip, IndexDip), (IndexDip, IndexTip),
        (Wrist, MiddleMcp), (MiddleMcp, MiddlePip), (MiddlePip, MiddleDip), (MiddleDip, MiddleTip),
        (Wrist, RingMcp), (RingMcp, RingPip), (RingPip, RingDip), (RingDip, RingTip),
        (Wrist, LittleMcp), (LittleMcp, LittlePip), (LittlePip, LittleDip), (LittleDip, LittleTip),
    ]
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointPoint {
    pub position: Point,
    pub confidence: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hand {
    /// Mano izquierda o derecha de la persona, si se distingue.
    pub side: Option<Side>,
    pub confidence: f32,
    joints: [Option<JointPoint>; 21],
}

impl Hand {
    /// `None` si Vision no la ve con suficiente confianza.
    pub fn joint(&self, joint: Joint) -> Option<JointPoint> {
        self.joints[joint as usize]
    }

    pub fn visible_joints(&self) -> usize {
        self.joints.iter().flatten().count()
    }
}

pub struct HandDetector {
    request: Retained<VNDetectHumanHandPoseRequest>,
}

impl HandDetector {
    /// Por debajo de esto, Vision suele estar adivinando la posición.
    const MIN_JOINT_CONFIDENCE: f32 = 0.3;

    pub fn new(max_hands: usize) -> Self {
        // SAFETY: objeto recién creado, sin compartir.
        let request = unsafe {
            let request = VNDetectHumanHandPoseRequest::new();
            request.setMaximumHandCount(max_hands);
            request
        };
        Self { request }
    }

    pub fn detect(&mut self, frame: &Frame) -> Result<Vec<Hand>, String> {
        autoreleasepool(|_| {
            perform(frame, &self.request)?;
            // SAFETY: la petición ya ha terminado.
            let results = unsafe { self.request.results() };
            Ok(results
                .iter()
                .flat_map(|results| results.iter())
                .map(|observation| read_hand(&observation))
                .collect())
        })
    }
}

fn read_hand(observation: &VNHumanHandPoseObservation) -> Hand {
    let names = joint_names();
    let joints = names.map(|name| {
        // SAFETY: `name` es una de las constantes de Vision.
        let point = unsafe { observation.recognizedPointForJointName_error(name) }.ok()?;
        // SAFETY: lecturas de un resultado inmutable.
        let (x, y, confidence) = unsafe { (point.x(), point.y(), point.confidence()) };
        (confidence >= HandDetector::MIN_JOINT_CONFIDENCE).then(|| JointPoint {
            position: Point::from_vision(x, y),
            confidence,
        })
    });
    // SAFETY: lecturas de un resultado inmutable.
    let (side, confidence) = unsafe { (observation.chirality(), observation.confidence()) };
    Hand {
        side: match side {
            VNChirality::Left => Some(Side::Left),
            VNChirality::Right => Some(Side::Right),
            _ => None,
        },
        confidence,
        joints,
    }
}

/// Nombres de Vision en el orden de [`Joint::ALL`].
fn joint_names() -> [&'static VNHumanHandPoseObservationJointName; 21] {
    // SAFETY: constantes del sistema.
    unsafe {
        [
            VNHumanHandPoseObservationJointNameWrist,
            VNHumanHandPoseObservationJointNameThumbCMC,
            VNHumanHandPoseObservationJointNameThumbMP,
            VNHumanHandPoseObservationJointNameThumbIP,
            VNHumanHandPoseObservationJointNameThumbTip,
            VNHumanHandPoseObservationJointNameIndexMCP,
            VNHumanHandPoseObservationJointNameIndexPIP,
            VNHumanHandPoseObservationJointNameIndexDIP,
            VNHumanHandPoseObservationJointNameIndexTip,
            VNHumanHandPoseObservationJointNameMiddleMCP,
            VNHumanHandPoseObservationJointNameMiddlePIP,
            VNHumanHandPoseObservationJointNameMiddleDIP,
            VNHumanHandPoseObservationJointNameMiddleTip,
            VNHumanHandPoseObservationJointNameRingMCP,
            VNHumanHandPoseObservationJointNameRingPIP,
            VNHumanHandPoseObservationJointNameRingDIP,
            VNHumanHandPoseObservationJointNameRingTip,
            VNHumanHandPoseObservationJointNameLittleMCP,
            VNHumanHandPoseObservationJointNameLittlePIP,
            VNHumanHandPoseObservationJointNameLittleDIP,
            VNHumanHandPoseObservationJointNameLittleTip,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joints_are_indexed_in_order() {
        for (i, joint) in Joint::ALL.into_iter().enumerate() {
            assert_eq!(joint as usize, i);
        }
    }

    #[test]
    fn finds_nothing_in_a_blank_image() {
        let frame = Frame::from_rgba(640, 360, &[128; 640 * 360 * 4]).unwrap();
        assert_eq!(HandDetector::new(2).detect(&frame), Ok(vec![]));
    }
}
