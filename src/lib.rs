//! Experimental QCADesigner-E migration. See README for numerical limitations.
#![forbid(unsafe_code)]
pub mod coherence;
pub mod editor;
pub mod experiment;
pub mod graph;
pub mod legacy;
pub mod print;
pub mod regression;
pub mod sim;
pub type Result<T> = std::result::Result<T, String>;
