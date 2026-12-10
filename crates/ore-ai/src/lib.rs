//! Ore's assistant, on a model the person brings their own key to: OpenAI's, Google's Gemini,
//! Anthropic's Claude, or any server that speaks OpenAI's Chat Completions API, a model running
//! on this computer among them ([`Provider`]).
//!
//! The person sets it up once in Settings ([`Setup`]): the provider, their key for it (kept in
//! the system's credential store, never here), the model, and for a compatible server its
//! address ([`Endpoint`]). Nothing goes to a provider until they ask for something ([`Task`]):
//! what a conversation says, a message written from a few words of theirs, or their own words
//! rewritten.
//!
//! This crate is the domain alone, with no I/O and no UI: it says what to ask ([`Prompt`]), makes
//! the request each provider takes ([`Call`]) and reads its answer back, or why there is none
//! ([`Failure`]). The app sends the requests; the features show where each thing asked stands
//! ([`Asking`]), and what a model wrote ([`Text`]).

#![forbid(unsafe_code)]

mod asking;
mod endpoint;
mod failure;
mod prompt;
mod provider;
mod setup;
mod text;
mod wire;

pub use asking::{AskId, Asking, Event as AskingEvent};
pub use endpoint::{Endpoint, EndpointProblem};
pub use failure::Failure;
pub use prompt::{Context, Prompt, Rewrite, Task};
pub use provider::Provider;
pub use setup::{Change, Offer, Ready, Setup, Unready};
pub use text::{Block, Text, tidy};
pub use wire::{Call, Method, answer, ask, list_models, models};
