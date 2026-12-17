//! Labely studio: the egui desktop app. The lib target is driven by egui_kittest tests; the
//! bin target (`labely-studio`) opens a window.

pub mod agent_folders;
pub mod app;
pub mod canvas;
pub mod data;
pub mod devices;
pub mod dialogs;
pub mod doc_view;
pub mod drop;
pub mod export;
pub mod files;
pub mod home;
mod icon_paths;
pub mod icons;
pub mod inspector;
pub mod jobs;
pub mod mcp_host;
pub mod menu;
pub mod panels;
pub mod paper;
pub mod pdf_import;
pub mod prefs;
pub mod print;
pub mod printers;
pub mod recovery;
pub mod rich;
pub mod share;
pub mod shell;
pub mod templates;
pub mod theme;
pub mod widgets;
pub mod work;

pub use app::{LabelyApp, StudioOptions};
