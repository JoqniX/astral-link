#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod model;
#[cfg(windows)] mod detect;
#[cfg(windows)] mod rpc;
#[cfg(windows)] mod windows_app;

#[cfg(windows)]
fn main() { windows_app::main(); }
#[cfg(not(windows))]
fn main() { eprintln!("Astral Link is a Windows desktop companion."); }
