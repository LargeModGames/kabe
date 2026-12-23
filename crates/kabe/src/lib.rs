//! Core shader host for kabe.

pub mod aa;
pub mod audio;
pub mod command;
mod graph;
mod hlsl;
#[cfg(windows)]
pub mod icon;
pub mod library;
pub mod lyrics;
pub mod manifest;
pub mod media;
pub mod pacing;
pub mod passes;
pub mod pause;
pub mod picture;
pub mod png;
pub mod power;
pub mod render;
pub mod settings;
pub mod shader;
pub mod surface;
pub mod text;
pub mod wallpaper;
