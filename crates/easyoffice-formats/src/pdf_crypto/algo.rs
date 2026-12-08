//! Clean-room ISO 32000-2:2020 §7.6.4 Standard Security Handler (`V=5, R=5/6`, AES-256-CBC)
//! key derivation, `/Perms` verification, and PDF string/stream encryption primitives (`PD-425`, `PD-472`).
//!
//! Implemented directly from ISO 32000-2:2020 §§7.6.3–7.6.4 (Algorithm 2.A, Algorithm 2.B,
//! Algorithms 8–10, and Table 22) over the workspace `aes`, `cbc`, `sha2`, `getrandom`, and `subtle`
//! crates, with constant-time comparisons, explicit Algorithm 2.B round bounds, and zeroized key buffers.

use aes::{Aes128, Aes256};
use cbc::cipher::{
    block_padding::NoPadding, Block, BlockCipherDecrypt, BlockCipherEncrypt, BlockModeDecrypt,
    BlockModeEncrypt, KeyInit, KeyIvInit,
};
use cbc::{Decryptor, Encryptor};
use sha2::{Digest as _, Sha256, Sha384, Sha512};
use subtle::ConstantTimeEq;

use crate::ooxml_crypto::{ZeroizingBuf, MAX_PASSWORD_BYTES};
use crate::EasyOfficeError;

/// ISO 32000-2 §7.6.4.3.3 truncates UTF-8 passwords to at most 127 bytes in Algorithm 2.B.
const R6_PASSWORD_MAX_LEN: usize = 127;
/// Algorithm 2.B termination requires `round >= 64` and `last_byte <= round - 32` (max 287 rounds).
const ALGO_2B_ROUND_LIMIT: u16 = 320;
const ALGO_2B_REPEAT_COUNT: usize = 64;
const AES_BLOCK_LEN: usize = 16;
const FILE_KEY_LEN: usize = 32;
const ENTRY_HASH_LEN: usize = 32;
const ENTRY_FULL_LEN: usize = 48;
const PERMS_MAGIC: &[u8; 3] = b"adb";
/// Standard user permissions allowing print/copy/modify after opening with password (ISO 32000-2 Table 22).
pub(super) const DEFAULT_PERMS_P: i32 = -4;

pub(super) struct R6EncryptMaterial {
    pub(super) file_key: ZeroizingBuf,
    pub(super) file_id: [u8; 16],
    pub(super) u_entry: [u8; 48],
    pub(super) ue_entry: [u8; 32],
    pub(super) o_entry: [u8; 48],
    pub(super) oe_entry: [u8; 32],
    pub(super) perms: [u8; 16],
    pub(super) p_value: i32,
}

pub(super) struct R56DecryptParams<'a> {
    pub(super) revision: u8,
    pub(super) u_entry: &'a [u8],
    pub(super) ue_entry: &'a [u8],
    pub(super) o_entry: &'a [u8],
    pub(super) oe_entry: &'a [u8],
    pub(super) perms: Option<&'a [u8]>,
    pub(super) p_value: i32,
    pub(super) encrypt_metadata: bool,
}

pub(super) fn validate_pdf_password(
    password: &str,
    allow_empty: bool,
) -> Result<&[u8], EasyOfficeError> {
    let raw = password.as_bytes();
    if !allow_empty && raw.is_empty() {
        return Err(EasyOfficeError::InvalidArgument(
            "PDF 암호는 비어 있을 수 없습니다.".to_string(),
        ));
    }
    if raw.len() > MAX_PASSWORD_BYTES {
        return Err(EasyOfficeError::InvalidArgument(format!(
            "PDF 암호 길이가 허용 상한({MAX_PASSWORD_BYTES}바이트)을 초과했습니다."
        )));
    }
    Ok(&raw[..raw.len().min(R6_PASSWORD_MAX_LEN)])
}

fn fill_csprng(dest: &mut [u8]) -> Result<(), EasyOfficeError> {
    getrandom::fill(dest).map_err(|_| {
        EasyOfficeError::CorruptedContainer("PDF 암호화 난수 생성에 실패했습니다.".to_string())
    })
}

/// ISO 32000-2 Algorithms 8 & 9: wraps the 32-byte file key with AES-256-CBC (zero IV, no padding).
fn wrap_file_key(
    intermediate_key: &[u8; FILE_KEY_LEN],
    file_key: &[u8; FILE_KEY_LEN],
) -> Result<[u8; FILE_KEY_LEN], EasyOfficeError> {
    let mut wrapped = *file_key;
    let cipher = Encryptor::<Aes256>::new_from_slices(intermediate_key, &[0u8; AES_BLOCK_LEN])
        .map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF AES-256 키 래핑 초기화 실패".to_string())
        })?;
    cipher
        .encrypt_padded::<NoPadding>(&mut wrapped, FILE_KEY_LEN)
        .map_err(|_| EasyOfficeError::CorruptedContainer("PDF AES-256 키 래핑 실패".to_string()))?;
    Ok(wrapped)
}

/// ISO 32000-2 Algorithm 2.A: unwraps a 32-byte `/UE` or `/OE` entry with AES-256-CBC (zero IV).
fn unwrap_file_key(
    intermediate_key: &[u8; FILE_KEY_LEN],
    wrapped: &[u8],
) -> Result<ZeroizingBuf, EasyOfficeError> {
    if wrapped.len() != FILE_KEY_LEN {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF /UE 또는 /OE 키 길이가 32바이트가 아닙니다.".to_string(),
        ));
    }
    let mut plain = ZeroizingBuf(wrapped.to_vec());
    let cipher = Decryptor::<Aes256>::new_from_slices(intermediate_key, &[0u8; AES_BLOCK_LEN])
        .map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF AES-256 키 언래핑 초기화 실패".to_string())
        })?;
    cipher
        .decrypt_padded::<NoPadding>(&mut plain.0)
        .map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF AES-256 키 언래핑 실패".to_string())
        })?;
    Ok(plain)
}

/// Single-block AES-256-ECB helper for ISO 32000-2 Algorithm 10 (`/Perms` creation & verification).
fn transform_perms_block(
    file_key: &[u8],
    input: &[u8; AES_BLOCK_LEN],
    encrypt: bool,
) -> Result<[u8; AES_BLOCK_LEN], EasyOfficeError> {
    let cipher = Aes256::new_from_slice(file_key).map_err(|_| {
        EasyOfficeError::CorruptedContainer("PDF AES-256 ECB 초기화 실패".to_string())
    })?;
    let mut block_bytes = *input;
    let block: &mut Block<Aes256> = (&mut block_bytes).into();
    if encrypt {
        cipher.encrypt_block(block);
    } else {
        cipher.decrypt_block(block);
    }
    Ok(block_bytes)
}

/// ISO 32000-2 §7.6.4.3.3 Algorithm 2.B (`R=6`) and §7.6.4.3.3 initial SHA-256 hash (`R=5`).
pub(super) fn compute_hash_rev56(
    password: &[u8],
    salt: &[u8; 8],
    user_entry: Option<&[u8; ENTRY_FULL_LEN]>,
    revision: u8,
) -> Result<[u8; ENTRY_HASH_LEN], EasyOfficeError> {
    let mut initial = Sha256::new();
    initial.update(password);
    initial.update(salt);
    if let Some(u) = user_entry {
        initial.update(u);
    }
    let seed: [u8; ENTRY_HASH_LEN] = initial.finalize().into();
    if revision == 5 {
        return Ok(seed);
    }

    let mut digest_k = ZeroizingBuf(seed.to_vec());
    let u_bytes = user_entry.map_or(0, |u| u.len());
    let max_step_bytes = (password.len() + 64 + u_bytes) * ALGO_2B_REPEAT_COUNT;
    let mut expanded = ZeroizingBuf(Vec::with_capacity(max_step_bytes));

    for round in 1u16..=ALGO_2B_ROUND_LIMIT {
        expanded.0.clear();
        for _ in 0..ALGO_2B_REPEAT_COUNT {
            expanded.0.extend_from_slice(password);
            expanded.0.extend_from_slice(&digest_k.0);
            if let Some(u) = user_entry {
                expanded.0.extend_from_slice(u);
            }
        }

        let aes_key = &digest_k.0[..AES_BLOCK_LEN];
        let aes_iv = &digest_k.0[AES_BLOCK_LEN..FILE_KEY_LEN];
        let enc = Encryptor::<Aes128>::new_from_slices(aes_key, aes_iv).map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF Algorithm 2.B AES-128 초기화 실패".to_string())
        })?;
        let total_len = expanded.0.len();
        enc.encrypt_padded::<NoPadding>(&mut expanded.0, total_len)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer(
                    "PDF Algorithm 2.B AES-128 암호화 실패".to_string(),
                )
            })?;

        let first_block: [u8; AES_BLOCK_LEN] =
            expanded.0[..AES_BLOCK_LEN].try_into().map_err(|_| {
                EasyOfficeError::CorruptedContainer("PDF Algorithm 2.B 블록 길이 오류".to_string())
            })?;
        digest_k.0.clear();
        match u128::from_be_bytes(first_block) % 3 {
            0 => digest_k.0.extend_from_slice(&Sha256::digest(&expanded.0)),
            1 => digest_k.0.extend_from_slice(&Sha384::digest(&expanded.0)),
            _ => digest_k.0.extend_from_slice(&Sha512::digest(&expanded.0)),
        }

        if round >= 64 {
            let tail = *expanded.0.last().ok_or_else(|| {
                EasyOfficeError::CorruptedContainer(
                    "PDF Algorithm 2.B 버퍼가 비어 있습니다.".to_string(),
                )
            })?;
            if u16::from(tail) <= round - 32 {
                let mut result = [0u8; ENTRY_HASH_LEN];
                result.copy_from_slice(&digest_k.0[..ENTRY_HASH_LEN]);
                return Ok(result);
            }
        }
    }

    Err(EasyOfficeError::CorruptedContainer(
        "PDF Algorithm 2.B 반복 상한을 초과했습니다.".to_string(),
    ))
}

fn assemble_entry_and_wrapped_key(
    password: &[u8],
    file_key: &[u8; FILE_KEY_LEN],
    validation_salt: &[u8; 8],
    key_salt: &[u8; 8],
    user_entry: Option<&[u8; ENTRY_FULL_LEN]>,
) -> Result<([u8; ENTRY_FULL_LEN], [u8; FILE_KEY_LEN]), EasyOfficeError> {
    let val_hash = compute_hash_rev56(password, validation_salt, user_entry, 6)?;
    let mut entry = [0u8; ENTRY_FULL_LEN];
    entry[..ENTRY_HASH_LEN].copy_from_slice(&val_hash);
    entry[32..40].copy_from_slice(validation_salt);
    entry[40..48].copy_from_slice(key_salt);

    let key_hash = ZeroizingBuf(compute_hash_rev56(password, key_salt, user_entry, 6)?.to_vec());
    let key_arr: [u8; FILE_KEY_LEN] =
        key_hash.0.as_slice().try_into().map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF 중간 키 길이 오류".to_string())
        })?;
    let wrapped = wrap_file_key(&key_arr, file_key)?;
    Ok((entry, wrapped))
}

/// Generates CSPRNG key material and ISO 32000-2 `V=5, R=6` `/Encrypt` entries (Algorithms 8–10).
pub(super) fn build_r6_encrypt_material(
    user_password: &str,
) -> Result<R6EncryptMaterial, EasyOfficeError> {
    let pw = validate_pdf_password(user_password, false)?;
    let mut file_key = ZeroizingBuf(vec![0u8; FILE_KEY_LEN]);
    fill_csprng(&mut file_key.0)?;
    let fk_arr: [u8; FILE_KEY_LEN] =
        file_key.0.as_slice().try_into().map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF 파일 키 길이 오류".to_string())
        })?;

    let mut file_id = [0u8; 16];
    let mut salts = [[0u8; 8]; 4];
    let mut perms_nonce = [0u8; 4];
    fill_csprng(&mut file_id)?;
    for salt in &mut salts {
        fill_csprng(salt)?;
    }
    fill_csprng(&mut perms_nonce)?;

    let (u_entry, ue_entry) =
        assemble_entry_and_wrapped_key(pw, &fk_arr, &salts[0], &salts[1], None)?;
    let (o_entry, oe_entry) =
        assemble_entry_and_wrapped_key(pw, &fk_arr, &salts[2], &salts[3], Some(&u_entry))?;

    let mut perms_plain = [0u8; AES_BLOCK_LEN];
    perms_plain[0..4].copy_from_slice(&DEFAULT_PERMS_P.to_le_bytes());
    perms_plain[4..8].copy_from_slice(&[0xFF; 4]);
    perms_plain[8] = b'T';
    perms_plain[9..12].copy_from_slice(PERMS_MAGIC);
    perms_plain[12..16].copy_from_slice(&perms_nonce);
    let perms = transform_perms_block(&fk_arr, &perms_plain, true)?;

    Ok(R6EncryptMaterial {
        file_key,
        file_id,
        u_entry,
        ue_entry,
        o_entry,
        oe_entry,
        perms,
        p_value: DEFAULT_PERMS_P,
    })
}

fn split_entry_salts(entry: &[u8; ENTRY_FULL_LEN]) -> ([u8; 8], [u8; 8]) {
    let mut val_salt = [0u8; 8];
    let mut key_salt = [0u8; 8];
    val_salt.copy_from_slice(&entry[32..40]);
    key_salt.copy_from_slice(&entry[40..48]);
    (val_salt, key_salt)
}

fn verify_perms_entry(
    file_key: &[u8],
    params: &R56DecryptParams<'_>,
) -> Result<(), EasyOfficeError> {
    if params.revision != 6 && params.perms.is_none() {
        return Ok(());
    }
    let perms = params.perms.ok_or_else(|| {
        EasyOfficeError::CorruptedContainer("PDF R=6 /Perms 항목이 누락되었습니다.".to_string())
    })?;
    let perms_arr: [u8; AES_BLOCK_LEN] = perms.try_into().map_err(|_| {
        EasyOfficeError::CorruptedContainer(
            "PDF /Perms 항목 길이가 16바이트가 아닙니다.".to_string(),
        )
    })?;
    let decrypted = transform_perms_block(file_key, &perms_arr, false)?;
    let expected_meta = if params.encrypt_metadata { b'T' } else { b'F' };
    let expected_p = params.p_value.to_le_bytes();
    let valid = bool::from(
        decrypted[9..12].ct_eq(PERMS_MAGIC)
            & decrypted[0..4].ct_eq(&expected_p)
            & decrypted[8..9].ct_eq(&[expected_meta]),
    );
    if !valid {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF /Perms 무결성 검증에 실패했습니다.".to_string(),
        ));
    }
    Ok(())
}

/// Validates owner or user password in constant time and recovers the 32-byte file key (Algorithm 2.A).
pub(super) fn derive_r56_file_key(
    password: &str,
    params: &R56DecryptParams<'_>,
) -> Result<ZeroizingBuf, EasyOfficeError> {
    let pw = validate_pdf_password(password, true)?;
    if params.u_entry.len() < ENTRY_FULL_LEN || params.o_entry.len() < ENTRY_FULL_LEN {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF /U 또는 /O 암호화 항목 길이가 48바이트 미만입니다.".to_string(),
        ));
    }
    let u48: [u8; ENTRY_FULL_LEN] = params.u_entry[..ENTRY_FULL_LEN]
        .try_into()
        .map_err(|_| EasyOfficeError::CorruptedContainer("PDF /U 항목 형식 오류".to_string()))?;
    let o48: [u8; ENTRY_FULL_LEN] = params.o_entry[..ENTRY_FULL_LEN]
        .try_into()
        .map_err(|_| EasyOfficeError::CorruptedContainer("PDF /O 항목 형식 오류".to_string()))?;
    let (o_val_salt, o_key_salt) = split_entry_salts(&o48);
    let (u_val_salt, u_key_salt) = split_entry_salts(&u48);

    let owner_digest = compute_hash_rev56(pw, &o_val_salt, Some(&u48), params.revision)?;
    let user_digest = compute_hash_rev56(pw, &u_val_salt, None, params.revision)?;

    let file_key = if bool::from(owner_digest.ct_eq(&o48[..ENTRY_HASH_LEN])) {
        let inter = ZeroizingBuf(
            compute_hash_rev56(pw, &o_key_salt, Some(&u48), params.revision)?.to_vec(),
        );
        let inter_arr: [u8; FILE_KEY_LEN] = inter.0.as_slice().try_into().map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF 소유자 중간 키 오류".to_string())
        })?;
        unwrap_file_key(&inter_arr, params.oe_entry)?
    } else if bool::from(user_digest.ct_eq(&u48[..ENTRY_HASH_LEN])) {
        let inter =
            ZeroizingBuf(compute_hash_rev56(pw, &u_key_salt, None, params.revision)?.to_vec());
        let inter_arr: [u8; FILE_KEY_LEN] = inter.0.as_slice().try_into().map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF 사용자 중간 키 오류".to_string())
        })?;
        unwrap_file_key(&inter_arr, params.ue_entry)?
    } else {
        return Err(EasyOfficeError::WrongPassword);
    };

    verify_perms_entry(&file_key.0, params)?;
    Ok(file_key)
}

/// Encrypts a PDF string or stream using AES-256-CBC with a random 16-byte IV and PKCS#7 padding.
pub(super) fn aes256_cbc_encrypt_pdf(
    key: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, EasyOfficeError> {
    let mut iv = [0u8; AES_BLOCK_LEN];
    fill_csprng(&mut iv)?;
    let pad_len = AES_BLOCK_LEN - (plaintext.len() % AES_BLOCK_LEN);
    let ct_len = plaintext.len().checked_add(pad_len).ok_or_else(|| {
        EasyOfficeError::ResourceBudgetExceeded("PDF 암호화 블록 크기 초과".to_string())
    })?;
    let total_len = AES_BLOCK_LEN.checked_add(ct_len).ok_or_else(|| {
        EasyOfficeError::ResourceBudgetExceeded("PDF 암호화 출력 크기 초과".to_string())
    })?;
    let mut output = Vec::with_capacity(total_len);
    output.extend_from_slice(&iv);
    output.extend_from_slice(plaintext);
    output.resize(total_len, pad_len as u8);
    let enc = Encryptor::<Aes256>::new_from_slices(key, &iv).map_err(|_| {
        EasyOfficeError::CorruptedContainer("PDF AES-256-CBC 암호화 초기화 실패".to_string())
    })?;
    enc.encrypt_padded::<NoPadding>(&mut output[AES_BLOCK_LEN..], ct_len)
        .map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF AES-256-CBC 암호화 실패".to_string())
        })?;
    Ok(output)
}

/// Decrypts an ISO 32000-2 AES-256-CBC PDF string or stream (`IV || ciphertext`) with constant-time PKCS#7 verification.
pub(super) fn aes256_cbc_decrypt_pdf(key: &[u8], data: &[u8]) -> Result<Vec<u8>, EasyOfficeError> {
    if data.is_empty() {
        return Ok(Vec::new());
    }
    if data.len() < AES_BLOCK_LEN * 2 || !data.len().is_multiple_of(AES_BLOCK_LEN) {
        return Err(EasyOfficeError::CorruptedContainer(
            "암호화된 PDF 스트림/문자열 길이가 유효한 AES-CBC 블록 배수가 아닙니다.".to_string(),
        ));
    }
    let iv = &data[..AES_BLOCK_LEN];
    let mut plain = data[AES_BLOCK_LEN..].to_vec();
    let dec = Decryptor::<Aes256>::new_from_slices(key, iv).map_err(|_| {
        EasyOfficeError::CorruptedContainer("PDF AES-256-CBC 복호화 초기화 실패".to_string())
    })?;
    dec.decrypt_padded::<NoPadding>(&mut plain).map_err(|_| {
        EasyOfficeError::CorruptedContainer("PDF AES-256-CBC 복호화 실패".to_string())
    })?;

    let pad_byte = *plain.last().ok_or_else(|| {
        EasyOfficeError::CorruptedContainer("복호화된 PDF 블록이 비어 있습니다.".to_string())
    })?;
    let pad_len = usize::from(pad_byte);
    if pad_len == 0 || pad_len > AES_BLOCK_LEN || pad_len > plain.len() {
        return Err(EasyOfficeError::CorruptedContainer(
            "암호화된 PDF 데이터의 PKCS#7 패딩이 손상되었습니다.".to_string(),
        ));
    }
    let pad_offset = plain.len() - pad_len;
    let diff = plain[pad_offset..]
        .iter()
        .fold(0u8, |acc, &b| acc | (b ^ pad_byte));
    if diff != 0 {
        return Err(EasyOfficeError::CorruptedContainer(
            "암호화된 PDF 데이터의 PKCS#7 패딩이 일치하지 않습니다.".to_string(),
        ));
    }
    plain.truncate(pad_offset);
    Ok(plain)
}
