//! Sending a note to a running agent session in Hangar (ADR 0020): Hangar Note as the client of
//! Hangar's own server in contract 1, phase 2 (`docs/wiki/pages/syntheses/local-channel.md`,
//! "Hangar's side (phase 2)").
//!
//! - `client.rs`: `endpoint.json` from Hangar's data folder, the proven exchanges of `sessions`,
//!   `send` and `events`, and the checks of every answer.
//! - `text.rs`: Hangar's count of a text (at most 8000 characters after its cleaning, never cut).
//! - `link.rs`: what the windows see, the notes waiting in Hangar, and the `events` thread.
//! - `team.rs`: the client of Hangar's team routes (`team/status`, `team/open`, `team/seal`, ADR
//!   0022), which the shared notes of a team vault go through.

pub mod chat;
pub mod client;
pub mod link;
pub mod team;
pub mod text;

#[cfg(test)]
pub(crate) mod team_fake;
#[cfg(test)]
mod team_tests;
#[cfg(test)]
mod tests;

pub use self::client::{hangar_dir, HANGAR_DIR_ENV};
pub use self::link::{HangarLink, LinkSink, SendView, SessionView, SessionsView, WaitingNote};
