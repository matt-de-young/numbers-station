//! A gRPC service that broadcasts random numbers, inspired by radio
//! [numbers stations](https://en.wikipedia.org/wiki/Numbers_station).
//!
//! Clients create stations, optionally with a seed, and stream from them.
//! Every second each station broadcasts its next 7-digit number to all of its
//! listeners. Stations with the same seed broadcast the same sequence.

mod config;
pub mod proto;
mod server;
mod service;
mod station;
mod stream;
mod tasks;

pub use config::Config;
pub use server::{ServeError, serve};
