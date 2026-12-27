//! Gesto de pinza entre índice y pulgar: medida, fases, calibración y ajustes.
//!
//! No mueve el ratón: [`Engine`] devuelve las [`Action`] que habría que hacer.

mod calibration;
mod config;
mod engine;
mod filter;
mod pinch;

pub use calibration::{Calibration, Step};
pub use config::{Config, Thresholds};
pub use engine::{Action, Engine, Geometry, Phase, Update};
pub use pinch::Pinch;
