//! 密码哈希：argon2id（ADR-0003 D4，不兼容 LFM2 旧哈希）。
//!
//! pass_hash 存 PHC 字符串（自带 salt 与参数）；salt 列保留兼容语义。

use argon2::password_hash::{
    rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString,
};
use argon2::Argon2;

use crate::error::DbError;

/// 生成 argon2id PHC 哈希串。
pub fn hash_password(password: &str) -> Result<String, DbError> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| DbError::Hash(e.to_string()))?;
    Ok(hash.to_string())
}

/// 校验密码与 PHC 哈希串。
pub fn verify_password(password: &str, phc: &str) -> Result<bool, DbError> {
    let parsed = PasswordHash::new(phc).map_err(|e| DbError::Hash(e.to_string()))?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok())
}

/// 异步哈希：argon2 是 CPU 密集操作，必须在 blocking 线程池执行，
/// 否则会占死 tokio worker（100 并发注册实测超时，P1-T07 检出）。
pub async fn hash_password_async(password: &str) -> Result<String, DbError> {
    let pw = password.to_string();
    tokio::task::spawn_blocking(move || hash_password(&pw))
        .await
        .map_err(|e| DbError::Hash(format!("join: {e}")))?
}

/// 异步校验（同上，blocking 线程池执行）。
pub async fn verify_password_async(password: &str, phc: &str) -> Result<bool, DbError> {
    let pw = password.to_string();
    let phc = phc.to_string();
    tokio::task::spawn_blocking(move || verify_password(&pw, &phc))
        .await
        .map_err(|e| DbError::Hash(format!("join: {e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_verify_roundtrip() {
        let h = hash_password("s3cret-pass").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_password("s3cret-pass", &h).unwrap());
        assert!(!verify_password("wrong", &h).unwrap());
    }

    #[test]
    fn salts_differ_per_hash() {
        let a = hash_password("same").unwrap();
        let b = hash_password("same").unwrap();
        assert_ne!(a, b);
        assert!(verify_password("same", &a).unwrap());
        assert!(verify_password("same", &b).unwrap());
    }

    #[test]
    fn bad_phc_is_error() {
        assert!(verify_password("x", "not-a-phc").is_err());
    }
}
