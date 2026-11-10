use bip39::{Mnemonic, WordCount};

#[derive(Debug, thiserror::Error)]
pub enum MnemonicError {
    #[error("invalid mnemonic: {0}")]
    Invalid(#[from] bip39::Error),
}

pub fn generate_mnemonic() -> Mnemonic {
    Mnemonic::generate(WordCount::Words24).expect("Words24 is always a valid word count")
}

pub fn parse_mnemonic(words: &str) -> Result<Mnemonic, MnemonicError> {
    Mnemonic::parse_normalized(words).map_err(MnemonicError::from)
}

/// The `hsm_secret` file content CLN's `lightning-hsmtool generatehsm`
/// writes for the "mnemonic without passphrase" format: 32 zero bytes
/// (the no-passphrase sentinel `derive_seed_hash` writes) followed by
/// the mnemonic's ASCII text, no trailing newline. CLN derives the
/// actual BIP32 seed from the mnemonic itself at startup via the
/// standard BIP39 algorithm, so there is nothing else to compute here.
/// See `common/hsm_secret.c` in ElementsProject/lightning.
pub fn hsm_secret_file(mnemonic: &Mnemonic) -> Vec<u8> {
    let mut out = vec![0u8; 32];
    out.extend_from_slice(mnemonic.to_string().as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_mnemonic_round_trips_through_parse() {
        let mnemonic = generate_mnemonic();
        assert_eq!(mnemonic.word_count(), 24);

        let parsed = parse_mnemonic(&mnemonic.to_string()).unwrap();
        assert_eq!(parsed, mnemonic);
    }

    #[test]
    fn hsm_secret_file_is_32_zero_bytes_then_the_mnemonic_text() {
        let mnemonic = generate_mnemonic();
        let file = hsm_secret_file(&mnemonic);

        assert_eq!(&file[..32], &[0u8; 32]);
        assert_eq!(&file[32..], mnemonic.to_string().as_bytes());
    }

    #[test]
    fn same_mnemonic_produces_the_same_hsm_secret_file() {
        let mnemonic = generate_mnemonic();
        assert_eq!(hsm_secret_file(&mnemonic), hsm_secret_file(&mnemonic));
    }

    #[test]
    fn rejects_garbage_input() {
        assert!(parse_mnemonic("not a real mnemonic").is_err());
    }
}
