//! Pure logic ported from the Python backend. Everything here is a plain function of
//! its inputs: no clock, no randomness, no I/O. That is what makes it checkable.
//!
//! Text is taken as a slice of Unicode code points (`&[u32]`), not as `&str`, because a
//! Python `str` can hold lone surrogates and a Rust `str` cannot. The backend treats
//! those as an input to reject, so the port has to be able to see them.

pub mod chat;
pub mod court;
pub mod email;
pub mod messages;
pub mod names;
pub mod pyfloat;
pub mod pyjson;
pub mod text;
pub mod validate;

#[cfg(kani)]
mod kani_proofs;
