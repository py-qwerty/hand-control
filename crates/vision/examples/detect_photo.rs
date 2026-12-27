//! Escribe lo que se detecta en unas fotos.
//!
//! Uso: `cargo run -p hand-vision --example detect_photo -- foto.jpg ...`

use std::path::PathBuf;

use hand_vision::{EyeDetector, Frame, HandDetector, Joint};

fn main() -> Result<(), String> {
    let mut hands = HandDetector::new(2);
    let mut eyes = EyeDetector::new();
    for path in std::env::args_os().skip(1).map(PathBuf::from) {
        let frame = Frame::open(&path)?;
        println!("{} ({}×{})", path.display(), frame.width(), frame.height());
        for hand in hands.detect(&frame)? {
            println!(
                "  mano {:?}: {}/21 puntos, confianza {:.2}",
                hand.side,
                hand.visible_joints(),
                hand.confidence
            );
            for joint in Joint::ALL {
                if let Some(p) = hand.joint(joint) {
                    println!(
                        "    {joint:?}: {:.3}, {:.3} ({:.2})",
                        p.position.x, p.position.y, p.confidence
                    );
                }
            }
        }
        for eyes in eyes.detect(&frame)? {
            println!("  ojos, confianza {:.2}", eyes.confidence);
            for (name, eye) in [("izquierdo", &eyes.left), ("derecho", &eyes.right)] {
                println!(
                    "    {name}: centro {:?}, pupila {:?}, apertura {:.2}",
                    eye.center(),
                    eye.pupil,
                    eye.openness
                );
            }
        }
    }
    Ok(())
}
