//! What Kanso decides about addresses before Servo sees them.
//!
//! The request blocker (`adblock`) and the tracker heuristics will live here
//! too, called from `engine::delegate::load_web_resource`.

mod address;
mod https_only;

pub use address::{Destination, parse};
pub use https_only::upgrade;
