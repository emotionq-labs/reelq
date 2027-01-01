//! Client library behind the `reelq` command: everything that talks to the LTX API or decides what a
//! request costs. It never prints and never asks questions; that is the CLI's job.
pub mod client;
pub mod config;
pub mod endpoints;
pub mod error;
pub mod jobs;
pub mod media;
pub mod models;
pub mod output;
pub mod pricing;
pub mod upload;

pub use error::{Error, Result};
