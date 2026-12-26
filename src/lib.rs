//! dotsync keeps dotfiles in sync between a machine and a mirror repository.
//! The engine computes data and renders nothing; the classic line renderer,
//! the cockpit and the headless verbs each draw the same values.

pub mod backup;
pub mod cli;
pub mod cockpit;
pub mod config;
pub mod drift;
pub mod engine;
pub mod error;
pub mod fnmatch;
pub mod fsutil;
pub mod history;
pub mod hook;
pub mod manifest;
pub mod mapping;
pub mod outcome;
pub mod paths;
pub mod plan;
pub mod render;
pub mod repo;
pub mod run;
pub mod state;
pub mod textdiff;
pub mod transfer;
pub mod ui;
pub mod watch;
