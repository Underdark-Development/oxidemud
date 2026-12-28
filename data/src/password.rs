use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};

pub fn hash_password(password: &str) -> Result<String, argon2::password_hash::Error> {
    let hash = Argon2::default().hash_password(password.as_bytes())?;
    Ok(hash.to_string())
}

pub fn verify_password(password: &str, hash: &str) -> Result<bool, argon2::password_hash::Error> {
    let parsed_hash = PasswordHash::new(hash)?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hash_and_verify() {
        let hash = hash_password("hunter2").unwrap();
        assert!(verify_password("hunter2", &hash).unwrap());
        assert!(!verify_password("wrong", &hash).unwrap());
    }

    #[test]
    fn test_verifies_legacy_argon2_v05_hash() {
        const LEGACY_V05_HASH: &str =
            "$argon2id$v=19$m=19456,t=2,p=1$6DL/MKks/nD4ygiBfJpNwg$NqInd5LLRDn96+vY8zNZgWNXSEqKC2WPfdBwm6la9YY";
        assert!(verify_password("hunter2", LEGACY_V05_HASH).unwrap());
        assert!(!verify_password("wrong", LEGACY_V05_HASH).unwrap());
    }

    #[test]
    fn test_hash_is_different_each_time() {
        let h1 = hash_password("same").unwrap();
        let h2 = hash_password("same").unwrap();
        assert_ne!(h1, h2);
        assert!(verify_password("same", &h1).unwrap());
        assert!(verify_password("same", &h2).unwrap());
    }
}
