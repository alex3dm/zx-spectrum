#![forbid(unsafe_code)]

mod audio;
pub mod bus;
pub mod cpu;
pub mod input;
pub mod machine;
mod memory;
mod ula;
mod video;

pub use machine::{Config, Error, Machine};
