//! Shared test helpers that need dev-only crates, so they cannot live in
//! `src/testing.rs`.

#![allow(dead_code)]

pub mod ai;
pub mod antivirus;
pub mod arriving;
pub mod authority;
pub mod benchmark;
pub mod cases;
pub mod findings;
pub mod folders;
pub mod logs;
pub mod meaning;
pub mod passkey;
pub mod pdfs;
pub mod reading;
pub mod search;
pub mod security;
pub mod storage;
pub mod switching;
pub mod tools;
pub mod trash;
pub mod zips;
