//! Core of the Elden Ring randomizer key item tracker.
//!
//! Nothing here touches the game: it reads the randomizer's files and turns a
//! [`tracker::Snapshot`] of the player's state into a [`tracker::View`].

pub mod data;
pub mod expr;
pub mod items;
pub mod logic;
pub mod spoiler;
pub mod tracker;

pub use tracker::{Seed, Snapshot, SpoilerLevel, Status, View};
