//! What Kanso decides about addresses before Servo sees them.
//!
//! The tracker heuristics will live here too, called from `engine::shield`.

mod address;
pub mod blocker;
mod https_only;

pub use address::{Destination, parse};
pub use https_only::upgrade;
