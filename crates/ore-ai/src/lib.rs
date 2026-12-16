//! Ore's assistant, on a model the person brings their own key to: OpenAI's, Google's Gemini,
//! Anthropic's Claude, or any server that speaks OpenAI's Chat Completions API, a model running
//! on this computer among them ([`Provider`]).
//!
//! The person sets it up once in Settings ([`Setup`]): the provider, their key for it (kept in
//! the system's credential store, never here), the model, and for a compatible server its
//! address ([`Endpoint`]). Nothing goes to a provider until they ask for something ([`Task`]):
//! what mail says, summed up or in their own language ([`Language`]); a message written from a
//! few words of theirs, or their own words rewritten, as they themselves write once Ore has
//! learned how ([`style`]); or a question about the mail they have open, and the mail they add to
//! it ([`Source`]), a file that came with it among that ([`files`]), in the chat beside it
//! ([`Question`], [`Reply`]), whose chats are kept from one run to the next ([`KeptChat`]); or
//! what to do with the mail in their inbox, for them to approve ([`autopilot`]).
//!
//! This crate is the domain alone, with no I/O and no UI: it says what to ask ([`Prompt`]), makes
//! the request each provider takes ([`Call`]) and reads its answer back as it comes
//! ([`Listening`]), or why there is none ([`Failure`]). The app sends the requests; the features
//! show where each thing asked stands ([`Asking`]), and what a model wrote ([`Text`]).

#![forbid(unsafe_code)]

mod asking;
pub mod autopilot;
mod chat;
mod endpoint;
mod failure;
pub mod files;
mod history;
mod language;
mod prompt;
mod provider;
mod reply;
mod setup;
mod sources;
pub mod style;
mod text;
mod wire;

pub use asking::{AskId, Asking, Event as AskingEvent};
pub use chat::{Question, Starter};
pub use endpoint::{Endpoint, EndpointProblem};
pub use failure::Failure;
pub use files::{Enclosure, FilesRead, GivenFile, ReadFile};
pub use history::{ChatChange, KeptChat, KeptExchange};
pub use language::{Language, Script};
pub use prompt::{Context, Prompt, Rewrite, Speaker, Task, Turn};
pub use provider::Provider;
pub use reply::{Part, Reply, cites};
pub use setup::{Change, Offer, Ready, Setup, Unready};
pub use sources::{Brief, Found, Group, MOST_MAIL, Numbers, Reading, Source, brief, read};
pub use text::{Block, Text, tidy};
pub use wire::{Call, Listening, Method, answer, ask, list_models, models};
