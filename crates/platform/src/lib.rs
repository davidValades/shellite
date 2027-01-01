//! Everything the shell asks of Windows, one module per feature.
//!
//! Slow or blocking calls run on worker threads and report back through a `Post` closure.
//! Nothing here knows about the interface.
pub mod access;
pub mod activator;
pub mod agents;
mod app_logo;
pub mod apps;
pub mod arranging;
pub mod arrive;
pub mod audio;
#[cfg(test)]
mod away;
pub mod bluetooth;
pub mod clipboard;
mod desk_account;
pub mod desk_drop;
pub mod desk_files;
mod desk_ghost;
mod desk_glass;
pub mod desk_icons;
pub mod desk_landing;
pub mod desk_menu;
pub mod desk_select;
mod desk_undo;
mod desk_widget_art;
pub mod desk_widgets;
pub mod desktop;
pub mod desktops;
pub mod displays;
pub mod files;
pub mod folders;
pub mod foreign;
pub mod frames;
pub mod image;
pub mod jumps;
pub mod keys;
pub mod layouts;
pub mod lock;
pub mod machine;
pub mod media;
pub mod net;
pub mod night;
pub mod notify;
pub mod params;
pub mod pawnio;
pub mod pointer;
pub mod power;
pub mod privacy;
pub mod recovery;
pub mod search_policy;
pub mod sqlite;
pub mod startup;
pub mod stats;
pub mod still;
pub mod taskbar;
pub mod theme;
pub mod thermal_service;
pub mod thermal_setup;
pub mod tiles;
pub mod tray;
pub mod usb;
pub mod util;
pub mod wallpaper;
pub mod web;
pub mod wins;
pub mod zones;

use std::sync::Arc;

/// How a worker thread reports back.
pub type Post<T> = Arc<dyn Fn(T) + Send + Sync>;

pub use windows::core::{Error, Result};

pub mod sensors;
