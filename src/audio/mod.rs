//! Audio playback: queue/repeat logic, the rodio output wrapper, and HTTP MP3
//! streaming.

pub mod player;
pub mod queue;
pub mod stream;

pub use player::{AudioPlayer, OutputDevice, output_devices};
