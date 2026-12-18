//! Aethershot: capture the screen, mark it up, copy, save or pin it.
//!
//! Everything that does not need a window lives here and is tested without one:
//! the command line, the settings, the file names, the regions, the annotations
//! and the drawing of them.

pub mod capture;
pub mod cli;
pub mod config;
pub mod export;
pub mod filename;
pub mod gui;
pub mod image_io;
pub mod keys;
pub mod model;
pub mod notify;
pub mod outputs;
pub mod region;
pub mod render;
pub mod screencopy;
pub mod text;
