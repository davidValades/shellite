//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod agents;
pub mod appbar;
pub mod badges;
pub mod basics;
pub mod bubble;
pub mod calc;
pub mod codes;
pub mod config;

pub mod date;
pub mod desktops;
pub mod edit;
pub mod emoji;
pub mod feeds;
pub mod i18n;
pub mod icons;
pub mod ics;
pub mod jumps;
pub mod layout;
pub mod looks;
pub mod monitor;
pub mod networks;
pub mod places;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod screens;
pub mod search;
pub mod session;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod tiles;
pub mod toast;
pub mod tray_menu;
pub mod usage;
pub mod usb;
pub mod widgets;

pub use smooth_shapes::{color, geom, pack, rect, Rect};

/// The one place the product name lives.
pub const APP: &str = "Shellite";

pub mod zones;
