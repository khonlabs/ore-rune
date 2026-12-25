//! Internet mail format for Ore: reads RFC 5322 / MIME messages into Ore's mail domain and writes
//! the messages Ore sends. Pure functions over bytes: no UI, no I/O, no clock.
//!
//! Every reader is lenient, as mail in the wild needs, and linear in its input however the input is
//! crafted: a message is untrusted data from anyone who can send mail.

#![forbid(unsafe_code)]

pub mod address;
pub mod builder;
pub mod charset;
mod cms;
pub mod content_id;
pub mod date;
pub mod document;
pub mod enclosing;
pub mod encoded_word;
mod entities;
mod flowed;
pub mod formatted;
pub mod headers;
pub mod layout;
pub mod linkify;
pub mod listing;
pub mod mailto;
pub mod message;
mod packed;
pub mod part;
pub mod passing_on;
pub mod printout;
mod safety;
pub mod text;
mod tnef;
pub mod transfer;
