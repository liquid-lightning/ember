use secp256k1::ecdsa::Signature;
use secp256k1::{Message, PublicKey, Secp256k1};

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("node_id must be a 33-byte compressed secp256k1 pubkey: {0}")]
    InvalidNodeId(secp256k1::Error),
    #[error("signature must be a 64-byte compact ECDSA signature: {0}")]
    InvalidSignature(secp256k1::Error),
    #[error("challenge must be exactly 32 bytes")]
    BadChallengeLen,
    #[error("signature does not match node_id")]
    SignatureMismatch,
}

/// Verifies that `signature` is a valid ECDSA signature by `node_id` (a
/// compressed secp256k1 pubkey) over the raw 32-byte `challenge`.
///
/// This is ember's only proof that a `Register`/`Recover` caller controls
/// the auth key it claims as `node_id` — the key is a seed-derived identity
/// `ember-client` mints purely for this handshake, separate from the real
/// CLN node key (which ember derives server-side straight from the
/// submitted mnemonic via `mnemonic::hsm_secret_file`). The challenge is
/// server-generated random data, not attacker-controlled, so signing it
/// directly as an ECDSA message digest (no extra hashing/prefix) is safe.
pub fn verify_challenge_signature(
    node_id: &[u8],
    challenge: &[u8],
    signature: &[u8],
) -> Result<(), AuthError> {
    if challenge.len() != 32 {
        return Err(AuthError::BadChallengeLen);
    }
    let pubkey = PublicKey::from_slice(node_id).map_err(AuthError::InvalidNodeId)?;
    let sig = Signature::from_compact(signature).map_err(AuthError::InvalidSignature)?;
    let msg = Message::from_digest_slice(challenge).map_err(AuthError::InvalidNodeId)?;

    Secp256k1::verification_only()
        .verify_ecdsa(&msg, &sig, &pubkey)
        .map_err(|_| AuthError::SignatureMismatch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use secp256k1::rand::{self, RngCore};

    fn challenge() -> [u8; 32] {
        let mut c = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut c);
        c
    }

    #[test]
    fn valid_signature_is_accepted() {
        let secp = Secp256k1::new();
        let (sk, pk) = secp.generate_keypair(&mut rand::thread_rng());
        let challenge = challenge();
        let msg = Message::from_digest_slice(&challenge).unwrap();
        let sig = secp.sign_ecdsa(&msg, &sk);

        verify_challenge_signature(&pk.serialize(), &challenge, &sig.serialize_compact())
            .expect("valid signature must verify");
    }

    #[test]
    fn signature_from_a_different_key_is_rejected() {
        let secp = Secp256k1::new();
        let (sk_wrong, _pk_wrong) = secp.generate_keypair(&mut rand::thread_rng());
        let (_sk, pk) = secp.generate_keypair(&mut rand::thread_rng());
        let challenge = challenge();
        let msg = Message::from_digest_slice(&challenge).unwrap();
        let sig = secp.sign_ecdsa(&msg, &sk_wrong);

        let err = verify_challenge_signature(&pk.serialize(), &challenge, &sig.serialize_compact())
            .unwrap_err();
        assert!(matches!(err, AuthError::SignatureMismatch));
    }

    #[test]
    fn tampered_challenge_is_rejected() {
        let secp = Secp256k1::new();
        let (sk, pk) = secp.generate_keypair(&mut rand::thread_rng());
        let challenge = challenge();
        let msg = Message::from_digest_slice(&challenge).unwrap();
        let sig = secp.sign_ecdsa(&msg, &sk);

        let mut tampered = challenge;
        tampered[0] ^= 0xff;

        let err = verify_challenge_signature(&pk.serialize(), &tampered, &sig.serialize_compact())
            .unwrap_err();
        assert!(matches!(err, AuthError::SignatureMismatch));
    }
}
