//! ECMA-376 Standard Encryption (`[MS-OFFCRYPTO]` §§2.3.4.5–2.3.4.9, AES-128/192/256 ECB + SHA-1).

use aes::{Aes128, Aes192, Aes256};
#[cfg(test)]
use cbc::cipher::BlockCipherEncrypt;
use cbc::cipher::{Block, BlockCipherDecrypt, KeyInit};
use sha1::{Digest as _, Sha1};
use subtle::ConstantTimeEq;

use super::{password_utf16le, validate_encrypted_package_header, ZeroizingBuf};
use crate::EasyOfficeError;

const STANDARD_SPIN_COUNT: u32 = 50_000;
const FLAG_CRYPTO_API: u32 = 0x0000_0004;
const FLAG_AES: u32 = 0x0000_0020;
const FLAG_EXTERNAL: u32 = 0x0000_0010;
const ALG_AES_128: u32 = 0x0000_660E;
const ALG_AES_192: u32 = 0x0000_660F;
const ALG_AES_256: u32 = 0x0000_6610;
const ALG_HASH_SHA1: u32 = 0x0000_8004;
const AES_BLOCK_SIZE: usize = 16;
const SHA1_HASH_SIZE: usize = 20;

fn read_u32_le(bytes: &[u8], off: usize) -> Result<u32, EasyOfficeError> {
    let slice = off
        .checked_add(4)
        .and_then(|end| bytes.get(off..end))
        .ok_or_else(|| {
            EasyOfficeError::CorruptedContainer(
                "Standard EncryptionInfo 헤더 길이가 부족합니다.".to_string(),
            )
        })?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn aes_ecb_decrypt_in_place(key: &[u8], data: &mut [u8]) -> Result<(), EasyOfficeError> {
    if !data.len().is_multiple_of(AES_BLOCK_SIZE) {
        return Err(EasyOfficeError::CorruptedContainer(
            "Standard 암호화 본문 길이가 AES 블록 크기(16)의 배수가 아닙니다.".to_string(),
        ));
    }
    match key.len() {
        16 => {
            let cipher = Aes128::new_from_slice(key).map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-128 키 초기화 실패".to_string())
            })?;
            for chunk in data.chunks_exact_mut(AES_BLOCK_SIZE) {
                let arr: &mut [u8; 16] = chunk.try_into().expect("16-byte AES block");
                let blk: &mut Block<Aes128> = arr.into();
                cipher.decrypt_block(blk);
            }
        }
        24 => {
            let cipher = Aes192::new_from_slice(key).map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-192 키 초기화 실패".to_string())
            })?;
            for chunk in data.chunks_exact_mut(AES_BLOCK_SIZE) {
                let arr: &mut [u8; 16] = chunk.try_into().expect("16-byte AES block");
                let blk: &mut Block<Aes192> = arr.into();
                cipher.decrypt_block(blk);
            }
        }
        32 => {
            let cipher = Aes256::new_from_slice(key).map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-256 키 초기화 실패".to_string())
            })?;
            for chunk in data.chunks_exact_mut(AES_BLOCK_SIZE) {
                let arr: &mut [u8; 16] = chunk.try_into().expect("16-byte AES block");
                let blk: &mut Block<Aes256> = arr.into();
                cipher.decrypt_block(blk);
            }
        }
        _ => {
            return Err(EasyOfficeError::SecurityViolation(
                "지원하지 않는 Standard AES 키 길이입니다.".to_string(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn aes_ecb_encrypt_in_place(key: &[u8], data: &mut [u8]) -> Result<(), EasyOfficeError> {
    if !data.len().is_multiple_of(AES_BLOCK_SIZE) {
        return Err(EasyOfficeError::InvalidArgument(
            "AES-ECB 평문 길이가 16의 배수가 아닙니다.".to_string(),
        ));
    }
    match key.len() {
        16 => {
            let cipher = Aes128::new_from_slice(key).expect("AES-128 key");
            for chunk in data.chunks_exact_mut(AES_BLOCK_SIZE) {
                let arr: &mut [u8; 16] = chunk.try_into().expect("16-byte block");
                let blk: &mut Block<Aes128> = arr.into();
                cipher.encrypt_block(blk);
            }
        }
        24 => {
            let cipher = Aes192::new_from_slice(key).expect("AES-192 key");
            for chunk in data.chunks_exact_mut(AES_BLOCK_SIZE) {
                let arr: &mut [u8; 16] = chunk.try_into().expect("16-byte block");
                let blk: &mut Block<Aes192> = arr.into();
                cipher.encrypt_block(blk);
            }
        }
        32 => {
            let cipher = Aes256::new_from_slice(key).expect("AES-256 key");
            for chunk in data.chunks_exact_mut(AES_BLOCK_SIZE) {
                let arr: &mut [u8; 16] = chunk.try_into().expect("16-byte block");
                let blk: &mut Block<Aes256> = arr.into();
                cipher.encrypt_block(blk);
            }
        }
        _ => {
            return Err(EasyOfficeError::InvalidArgument(
                "AES 키 길이는 16/24/32바이트여야 합니다.".to_string(),
            ));
        }
    }
    Ok(())
}

/// Derives the Standard AES encryption key per `[MS-OFFCRYPTO]` §2.3.4.7.
pub(crate) fn derive_standard_key(
    salt: &[u8; 16],
    password: &str,
    key_bytes: usize,
) -> ZeroizingBuf {
    let pw = password_utf16le(password);
    let mut h = ZeroizingBuf(vec![0u8; SHA1_HASH_SIZE]);
    // nosemgrep: insecure-hashes [MS-OFFCRYPTO] 표준 암호화가 키 유도에 SHA-1을 고정하므로 다른 해시로 바꾸면 기존 파일을 열지 못한다
    let mut hasher = Sha1::new();
    hasher.update(salt);
    hasher.update(&pw.0);
    h.0.copy_from_slice(&hasher.finalize());

    for iter in 0..STANDARD_SPIN_COUNT {
        // nosemgrep: insecure-hashes 위와 같은 [MS-OFFCRYPTO] 표준 키 유도의 스핀 반복
        let mut iter_hasher = Sha1::new();
        iter_hasher.update(iter.to_le_bytes());
        iter_hasher.update(&h.0);
        h.0.copy_from_slice(&iter_hasher.finalize());
    }

    // nosemgrep: insecure-hashes 위와 같은 [MS-OFFCRYPTO] 표준 키 유도의 마무리 해시
    let mut final_hasher = Sha1::new();
    final_hasher.update(&h.0);
    final_hasher.update(0u32.to_le_bytes());
    let h_final = ZeroizingBuf(final_hasher.finalize().to_vec());

    let mut buf1 = ZeroizingBuf(vec![0x36u8; 64]);
    let mut buf2 = ZeroizingBuf(vec![0x5Cu8; 64]);
    for i in 0..SHA1_HASH_SIZE {
        buf1.0[i] ^= h_final.0[i];
        buf2.0[i] ^= h_final.0[i];
    }
    let x1 = Sha1::digest(&buf1.0);
    let x2 = Sha1::digest(&buf2.0);

    let mut x3 = ZeroizingBuf(Vec::with_capacity(40));
    x3.0.extend_from_slice(&x1);
    x3.0.extend_from_slice(&x2);
    ZeroizingBuf(x3.0[..key_bytes].to_vec())
}

pub(crate) struct StandardHeaderParams {
    pub(crate) key_bits: usize,
    pub(crate) salt: [u8; 16],
    pub(crate) encrypted_verifier: [u8; 16],
    pub(crate) encrypted_verifier_hash: [u8; 32],
}

/// Validates and parses an ECMA-376 Standard `EncryptionInfo` header and verifier (`[MS-OFFCRYPTO]`
/// §§2.3.4.5–2.3.4.6), rejecting external/RC4/non-SHA1/corrupted headers Fail-Closed.
pub(crate) fn parse_standard_header(
    enc_info: &[u8],
) -> Result<StandardHeaderParams, EasyOfficeError> {
    let top_flags = read_u32_le(enc_info, 4)?;
    if (top_flags & FLAG_EXTERNAL) != 0 {
        return Err(EasyOfficeError::SecurityViolation(
            "외부 확장 암호화 OOXML 문서는 지원하지 않습니다.".to_string(),
        ));
    }
    if (top_flags & FLAG_CRYPTO_API) == 0 || (top_flags & FLAG_AES) == 0 {
        return Err(EasyOfficeError::SecurityViolation(
            "AES 외의 구식 RC4 OOXML 암호화는 보안 정책상 지원하지 않습니다.".to_string(),
        ));
    }
    let header_size = read_u32_le(enc_info, 8)? as usize;
    let header_start = 12usize;
    let verifier_start = header_start.checked_add(header_size).ok_or_else(|| {
        EasyOfficeError::CorruptedContainer("Standard EncryptionHeader 크기 오버플로".to_string())
    })?;
    if header_size < 32 || verifier_start > enc_info.len() {
        return Err(EasyOfficeError::CorruptedContainer(
            "Standard EncryptionHeader 범위가 손상되었습니다.".to_string(),
        ));
    }

    let header_flags = read_u32_le(enc_info, header_start)?;
    if (header_flags & FLAG_EXTERNAL) != 0 {
        return Err(EasyOfficeError::SecurityViolation(
            "외부 확장 암호화 OOXML 문서는 지원하지 않습니다.".to_string(),
        ));
    }
    if (header_flags & FLAG_CRYPTO_API) == 0 || (header_flags & FLAG_AES) == 0 {
        return Err(EasyOfficeError::SecurityViolation(
            "AES 외의 구식 RC4 OOXML 암호화는 보안 정책상 지원하지 않습니다.".to_string(),
        ));
    }

    let alg_id = read_u32_le(enc_info, header_start + 8)?;
    let alg_id_hash = read_u32_le(enc_info, header_start + 12)?;
    let key_size_bits = read_u32_le(enc_info, header_start + 16)?;

    if alg_id_hash != 0 && alg_id_hash != ALG_HASH_SHA1 {
        return Err(EasyOfficeError::SecurityViolation(format!(
            "지원하지 않는 Standard 해시 알고리즘(0x{alg_id_hash:08X})입니다."
        )));
    }
    let key_bits = match (alg_id, key_size_bits) {
        (0 | ALG_AES_128, 0 | 128) => 128usize,
        (0, 192) | (ALG_AES_192, 0 | 192) => 192usize,
        (0, 256) | (ALG_AES_256, 0 | 256) => 256usize,
        _ => {
            return Err(EasyOfficeError::SecurityViolation(format!(
                "지원하지 않는 Standard 암호화 알고리즘/키 크기(alg=0x{alg_id:08X}, bits={key_size_bits})입니다."
            )));
        }
    };

    // EncryptionVerifier layout: saltSize(4) + salt(16) + encryptedVerifier(16) + verifierHashSize(4) + encryptedVerifierHash(32)
    let verifier = enc_info.get(verifier_start..).ok_or_else(|| {
        EasyOfficeError::CorruptedContainer(
            "Standard EncryptionVerifier가 누락되었습니다.".to_string(),
        )
    })?;
    if verifier.len() < 4 + 16 + 16 + 4 + 32 {
        return Err(EasyOfficeError::CorruptedContainer(
            "Standard EncryptionVerifier 크기가 부족합니다.".to_string(),
        ));
    }
    let salt_size = read_u32_le(verifier, 0)? as usize;
    if salt_size != 16 {
        return Err(EasyOfficeError::CorruptedContainer(format!(
            "Standard saltSize({salt_size})가 16이 아닙니다."
        )));
    }
    let mut salt = [0u8; 16];
    salt.copy_from_slice(&verifier[4..20]);
    let mut encrypted_verifier = [0u8; 16];
    encrypted_verifier.copy_from_slice(&verifier[20..36]);
    let hash_size = read_u32_le(verifier, 36)? as usize;
    if hash_size != SHA1_HASH_SIZE {
        return Err(EasyOfficeError::CorruptedContainer(format!(
            "Standard verifierHashSize({hash_size})가 20이 아닙니다."
        )));
    }
    let mut encrypted_verifier_hash = [0u8; 32];
    encrypted_verifier_hash.copy_from_slice(&verifier[40..72]);

    Ok(StandardHeaderParams {
        key_bits,
        salt,
        encrypted_verifier,
        encrypted_verifier_hash,
    })
}

/// Decrypts an ECMA-376 Standard Encryption container (`EncryptionInfo` v2.2/v3.2/v4.2).
pub(crate) fn decrypt_standard(
    enc_info: &[u8],
    enc_pkg: &[u8],
    password: &str,
) -> Result<Vec<u8>, EasyOfficeError> {
    let params = parse_standard_header(enc_info)?;
    let mut decrypted_verifier = ZeroizingBuf(params.encrypted_verifier.to_vec());
    let mut decrypted_hash = ZeroizingBuf(params.encrypted_verifier_hash.to_vec());

    let key = derive_standard_key(&params.salt, password, params.key_bits / 8);
    aes_ecb_decrypt_in_place(&key.0, &mut decrypted_verifier.0)?;
    aes_ecb_decrypt_in_place(&key.0, &mut decrypted_hash.0)?;

    let expected_hash = Sha1::digest(&decrypted_verifier.0);
    if !bool::from(
        expected_hash
            .as_slice()
            .ct_eq(&decrypted_hash.0[..SHA1_HASH_SIZE]),
    ) {
        return Err(EasyOfficeError::WrongPassword);
    }

    let (plain_len, ciphertext) = validate_encrypted_package_header(enc_pkg, AES_BLOCK_SIZE)?;
    let mut plain = ciphertext.to_vec();
    aes_ecb_decrypt_in_place(&key.0, &mut plain)?;
    plain.truncate(plain_len);
    if !plain.starts_with(&crate::FormatDetector::ZIP_MAGIC) {
        return Err(EasyOfficeError::CorruptedContainer(
            "복호화된 OOXML 컨테이너에 ZIP 시그니처가 없습니다.".to_string(),
        ));
    }
    Ok(plain)
}
