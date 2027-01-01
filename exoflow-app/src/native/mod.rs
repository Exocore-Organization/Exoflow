//! This client draws a snapshot of the local terminal session. It never loads
//! provider settings, starts model requests, or runs tools.
mod view;

pub use view::{View, install};

#[cfg(not(target_os = "android"))]
pub(crate) use view::launcher_icon;
