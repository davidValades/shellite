//! Everything the shell asks of Windows, one module per feature.
//!
//! Slow or blocking calls run on worker threads and report back through a `Post` closure.
//! Nothing here knows about the interface.
pub mod agents;
pub mod apps;
pub mod audio;
pub mod clipboard;
mod desk_account;
pub mod desk_drop;
pub mod desk_files;
pub mod desk_icons;
pub mod desk_menu;
pub mod desk_select;
mod desk_widget_art;
pub mod desk_widgets;
pub mod desktop;
pub mod desktops;
pub mod files;
pub mod folders;
pub mod image;
pub mod keys;
pub mod media;
pub mod net;
pub mod notify;
pub mod pawnio;
pub mod power;
pub mod privacy;
pub mod recovery;
pub mod sqlite;
pub mod stats;
pub mod taskbar;
pub mod thermal_service;
pub mod thermal_setup;
pub mod tray;
pub mod util;
pub mod wallpaper;
pub mod web;
pub mod wins;

use std::sync::Arc;

/// How a worker thread reports back.
pub type Post<T> = Arc<dyn Fn(T) + Send + Sync>;

pub use windows::core::{Error, Result};

pub mod sensors;
