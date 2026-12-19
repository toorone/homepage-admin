use sha2::{Digest, Sha256};
use std::fmt;

/// Content hash used for optimistic concurrency. `"absent"` means the file does not exist.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Hash(String);

impl Hash {
    pub fn of(bytes: &[u8]) -> Hash {
        Hash(hex::encode(Sha256::digest(bytes)))
    }
    pub fn absent() -> Hash {
        Hash("absent".to_string())
    }
    pub fn parse(s: &str) -> Hash {
        Hash(s.to_string())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Hash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
