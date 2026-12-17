//! Studio UI tests with egui_kittest: menus, canvas gestures, undo, and an agent editing the
//! open document over MCP (Phase 2 exit criterion, "live in the studio").
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod agents;
mod canvas;
mod common;
mod data;
mod editing;
mod export;
mod files;
mod inspector;
mod jobs;
mod operator;
#[cfg(feature = "pdf")]
mod pdf;
mod print;
mod printers;
mod quit;
mod recovery;
mod shell;
mod templates;
