use rand::RngCore;

/// A fresh, unsigned nonce for `GetChallenge`. Nothing currently
/// verifies a signature over it (see the `Register`/`Recover`
/// handlers) — it exists for shape parity with GL's challenge-based
/// auth, one step ahead of that auth actually being enforced.
pub fn generate() -> Vec<u8> {
    let mut bytes = vec![0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_32_bytes_and_varies_between_calls() {
        let a = generate();
        let b = generate();
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }
}
