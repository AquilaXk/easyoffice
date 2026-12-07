//! ISO 32000-2:2020 §7.6.4 Standard Security Handler (`V=5, R=5/6`, AES-256-CBC) key derivation,
//! verification, and per-string/stream encryption primitives (`PD-425`, `PD-472`).
//!
//! 참조 구현: `hayro-syntax` 0.9.0 (`src/crypto/mod.rs` lines 358-459 & 610-688, Apache-2.0 OR MIT,
//! Copyright (c) The Hayro Authors; see `THIRD_PARTY_NOTICES.md`) for Algorithm 2.B and Rev 5/6
//! key-derivation flow, adapted here to workspace `aes`/`cbc`/`sha2`/`getrandom`/`subtle` crates
//! with constant-time comparison, full `/Perms` verification, explicit round caps, and zeroized keys.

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

/// ISO 32000-2 §7.6.4.3.3 truncates UTF-8 passwords to at most 127 bytes inside Algorithm 2.B.
const PDF_R6_PASSWORD_TRUNC: usize = 127;
/// Algorithm 2.B stops once `round >= 64` and `last_byte <= round - 32` (worst case `255 + 32 = 287`).
const MAX_ALGO_2B_ROUNDS: u16 = 320;
const AES_BLOCK_SIZE: usize = 16;
const FILE_KEY_BYTES: usize = 32;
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
    let bytes = password.as_bytes();
    if !allow_empty && bytes.is_empty() {
        return Err(EasyOfficeError::InvalidArgument(
            "PDF 암호는 비어 있을 수 없습니다.".to_string(),
        ));
    }
    if bytes.len() > MAX_PASSWORD_BYTES {
        return Err(EasyOfficeError::InvalidArgument(format!(
            "PDF 암호 길이가 허용 상한({MAX_PASSWORD_BYTES}바이트)을 초과했습니다."
        )));
    }
    Ok(&bytes[..bytes.len().min(PDF_R6_PASSWORD_TRUNC)])
}

fn fill_random(buf: &mut [u8]) -> Result<(), EasyOfficeError> {
    getrandom::fill(buf).map_err(|_| {
        EasyOfficeError::CorruptedContainer("PDF 암호화 난수 생성에 실패했습니다.".to_string())
    })
}

fn aes256_cbc_zero_iv_encrypt_32(
    key: &[u8; 32],
    plain: &[u8; 32],
) -> Result<[u8; 32], EasyOfficeError> {
    let mut buf = *plain;
    let enc = Encryptor::<Aes256>::new_from_slices(key, &[0u8; 16]).map_err(|_| {
        EasyOfficeError::CorruptedContainer("PDF AES-256 키 래핑 초기화 실패".to_string())
    })?;
    enc.encrypt_padded::<NoPadding>(&mut buf, FILE_KEY_BYTES)
        .map_err(|_| EasyOfficeError::CorruptedContainer("PDF AES-256 키 래핑 실패".to_string()))?;
    Ok(buf)
}

fn aes256_cbc_zero_iv_decrypt_32(
    key: &[u8; 32],
    ct: &[u8],
) -> Result<ZeroizingBuf, EasyOfficeError> {
    if ct.len() != FILE_KEY_BYTES {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF /UE 또는 /OE 키 길이가 32바이트가 아닙니다.".to_string(),
        ));
    }
    let mut out = ZeroizingBuf(ct.to_vec());
    let dec = Decryptor::<Aes256>::new_from_slices(key, &[0u8; 16]).map_err(|_| {
        EasyOfficeError::CorruptedContainer("PDF AES-256 키 언래핑 초기화 실패".to_string())
    })?;
    dec.decrypt_padded::<NoPadding>(&mut out.0).map_err(|_| {
        EasyOfficeError::CorruptedContainer("PDF AES-256 키 언래핑 실패".to_string())
    })?;
    Ok(out)
}

fn aes256_ecb_block(
    key: &[u8],
    block_in: &[u8; 16],
    encrypt: bool,
) -> Result<[u8; 16], EasyOfficeError> {
    let cipher = Aes256::new_from_slice(key).map_err(|_| {
        EasyOfficeError::CorruptedContainer("PDF AES-256 ECB 초기화 실패".to_string())
    })?;
    let mut arr = *block_in;
    let blk: &mut Block<Aes256> = (&mut arr).into();
    if encrypt {
        cipher.encrypt_block(blk);
    } else {
        cipher.decrypt_block(blk);
    }
    Ok(arr)
}

/// ISO 32000-2 §7.6.4.3.3 Algorithm 2.B hash (Revision 6) and Revision 5 SHA-256 hash.
pub(super) fn compute_hash_rev56(
    password: &[u8],
    salt: &[u8; 8],
    user_entry: Option<&[u8; 48]>,
    revision: u8,
) -> Result<[u8; 32], EasyOfficeError> {
    let mut init = Sha256::new();
    init.update(password);
    init.update(salt);
    if let Some(u) = user_entry {
        init.update(u);
    }
    let first: [u8; 32] = init.finalize().into();
    if revision == 5 {
        return Ok(first);
    }
    let mut k = ZeroizingBuf(first.to_vec());
    let u_len = user_entry.map_or(0, |u| u.len());
    let max_unit = password.len() + 64 + u_len;
    let mut k1_buf = ZeroizingBuf(Vec::with_capacity(max_unit * 64));

    let mut round: u16 = 0;
    loop {
        if round >= MAX_ALGO_2B_ROUNDS {
            return Err(EasyOfficeError::CorruptedContainer(
                "PDF Algorithm 2.B 반복 상한을 초과했습니다.".to_string(),
            ));
        }
        k1_buf.0.clear();
        for _ in 0..64 {
            k1_buf.0.extend_from_slice(password);
            k1_buf.0.extend_from_slice(&k.0);
            if let Some(u) = user_entry {
                k1_buf.0.extend_from_slice(u);
            }
        }
        let enc = Encryptor::<Aes128>::new_from_slices(&k.0[..16], &k.0[16..32]).map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF Algorithm 2.B AES-128 초기화 실패".to_string())
        })?;
        let data_len = k1_buf.0.len();
        enc.encrypt_padded::<NoPadding>(&mut k1_buf.0, data_len)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer(
                    "PDF Algorithm 2.B AES-128 암호화 실패".to_string(),
                )
            })?;
        let head: [u8; 16] = k1_buf.0[..16].try_into().map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF Algorithm 2.B 블록 길이 오류".to_string())
        })?;
        let rem = u128::from_be_bytes(head) % 3;
        k.0.clear();
        match rem {
            0 => k.0.extend_from_slice(&Sha256::digest(&k1_buf.0)),
            1 => k.0.extend_from_slice(&Sha384::digest(&k1_buf.0)),
            _ => k.0.extend_from_slice(&Sha512::digest(&k1_buf.0)),
        }
        round += 1;
        if round > 63 {
            let last_byte = *k1_buf.0.last().ok_or_else(|| {
                EasyOfficeError::CorruptedContainer(
                    "PDF Algorithm 2.B 버퍼가 비어 있습니다.".to_string(),
                )
            })?;
            if u16::from(last_byte) <= round - 32 {
                break;
            }
        }
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&k.0[..32]);
    Ok(out)
}

/// Generates fresh CSPRNG key material and ISO 32000-2 V=5, R=6 `/Encrypt` entries.
pub(super) fn build_r6_encrypt_material(
    user_password: &str,
) -> Result<R6EncryptMaterial, EasyOfficeError> {
    let pw = validate_pdf_password(user_password, false)?;
    let mut file_key = ZeroizingBuf(vec![0u8; FILE_KEY_BYTES]);
    fill_random(&mut file_key.0)?;
    let mut file_id = [0u8; 16];
    let mut u_val_salt = [0u8; 8];
    let mut u_key_salt = [0u8; 8];
    let mut o_val_salt = [0u8; 8];
    let mut o_key_salt = [0u8; 8];
    let mut perms_rand = [0u8; 4];
    fill_random(&mut file_id)?;
    fill_random(&mut u_val_salt)?;
    fill_random(&mut u_key_salt)?;
    fill_random(&mut o_val_salt)?;
    fill_random(&mut o_key_salt)?;
    fill_random(&mut perms_rand)?;

    let fk_arr: [u8; 32] =
        file_key.0.as_slice().try_into().map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF 파일 키 길이 오류".to_string())
        })?;

    let u_hash = compute_hash_rev56(pw, &u_val_salt, None, 6)?;
    let mut u_entry = [0u8; 48];
    u_entry[..32].copy_from_slice(&u_hash);
    u_entry[32..40].copy_from_slice(&u_val_salt);
    u_entry[40..48].copy_from_slice(&u_key_salt);
    let u_inter = ZeroizingBuf(compute_hash_rev56(pw, &u_key_salt, None, 6)?.to_vec());
    let u_inter_arr: [u8; 32] =
        u_inter.0.as_slice().try_into().map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF 사용자 키 길이 오류".to_string())
        })?;
    let ue_entry = aes256_cbc_zero_iv_encrypt_32(&u_inter_arr, &fk_arr)?;

    let o_hash = compute_hash_rev56(pw, &o_val_salt, Some(&u_entry), 6)?;
    let mut o_entry = [0u8; 48];
    o_entry[..32].copy_from_slice(&o_hash);
    o_entry[32..40].copy_from_slice(&o_val_salt);
    o_entry[40..48].copy_from_slice(&o_key_salt);
    let o_inter = ZeroizingBuf(compute_hash_rev56(pw, &o_key_salt, Some(&u_entry), 6)?.to_vec());
    let o_inter_arr: [u8; 32] =
        o_inter.0.as_slice().try_into().map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF 소유자 키 길이 오류".to_string())
        })?;
    let oe_entry = aes256_cbc_zero_iv_encrypt_32(&o_inter_arr, &fk_arr)?;

    let mut perms_plain = [0u8; 16];
    perms_plain[0..4].copy_from_slice(&DEFAULT_PERMS_P.to_le_bytes());
    perms_plain[4..8].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
    perms_plain[8] = b'T';
    perms_plain[9..12].copy_from_slice(b"adb");
    perms_plain[12..16].copy_from_slice(&perms_rand);
    let perms = aes256_ecb_block(&fk_arr, &perms_plain, true)?;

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

/// Validates password (owner or user) in constant time and recovers the 32-byte file encryption key.
pub(super) fn derive_r56_file_key(
    password: &str,
    params: &R56DecryptParams<'_>,
) -> Result<ZeroizingBuf, EasyOfficeError> {
    let pw = validate_pdf_password(password, true)?;
    if params.u_entry.len() < 48 || params.o_entry.len() < 48 {
        return Err(EasyOfficeError::CorruptedContainer(
            "PDF /U 또는 /O 암호화 항목 길이가 48바이트 미만입니다.".to_string(),
        ));
    }
    let u48: [u8; 48] = params.u_entry[..48]
        .try_into()
        .map_err(|_| EasyOfficeError::CorruptedContainer("PDF /U 항목 형식 오류".to_string()))?;
    let o48: [u8; 48] = params.o_entry[..48]
        .try_into()
        .map_err(|_| EasyOfficeError::CorruptedContainer("PDF /O 항목 형식 오류".to_string()))?;
    let o_val_salt: [u8; 8] = o48[32..40].try_into().unwrap_or([0; 8]);
    let o_key_salt: [u8; 8] = o48[40..48].try_into().unwrap_or([0; 8]);
    let u_val_salt: [u8; 8] = u48[32..40].try_into().unwrap_or([0; 8]);
    let u_key_salt: [u8; 8] = u48[40..48].try_into().unwrap_or([0; 8]);

    let owner_check = compute_hash_rev56(pw, &o_val_salt, Some(&u48), params.revision)?;
    let user_check = compute_hash_rev56(pw, &u_val_salt, None, params.revision)?;

    let file_key = if bool::from(owner_check.ct_eq(&o48[..32])) {
        let inter = ZeroizingBuf(
            compute_hash_rev56(pw, &o_key_salt, Some(&u48), params.revision)?.to_vec(),
        );
        let inter_arr: [u8; 32] = inter.0.as_slice().try_into().map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF 소유자 중간 키 오류".to_string())
        })?;
        aes256_cbc_zero_iv_decrypt_32(&inter_arr, params.oe_entry)?
    } else if bool::from(user_check.ct_eq(&u48[..32])) {
        let inter =
            ZeroizingBuf(compute_hash_rev56(pw, &u_key_salt, None, params.revision)?.to_vec());
        let inter_arr: [u8; 32] = inter.0.as_slice().try_into().map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF 사용자 중간 키 오류".to_string())
        })?;
        aes256_cbc_zero_iv_decrypt_32(&inter_arr, params.ue_entry)?
    } else {
        return Err(EasyOfficeError::WrongPassword);
    };

    if params.revision == 6 || params.perms.is_some() {
        let perms = params.perms.ok_or_else(|| {
            EasyOfficeError::CorruptedContainer("PDF R=6 /Perms 항목이 누락되었습니다.".to_string())
        })?;
        let perms_arr: [u8; 16] = perms.try_into().map_err(|_| {
            EasyOfficeError::CorruptedContainer(
                "PDF /Perms 항목 길이가 16바이트가 아닙니다.".to_string(),
            )
        })?;
        let dec = aes256_ecb_block(&file_key.0, &perms_arr, false)?;
        let expected_meta = if params.encrypt_metadata { b'T' } else { b'F' };
        let p_bytes = params.p_value.to_le_bytes();
        let magic_ok = bool::from(dec[9..12].ct_eq(b"adb"));
        let p_ok = bool::from(dec[0..4].ct_eq(&p_bytes));
        let meta_ok = bool::from(dec[8..9].ct_eq(&[expected_meta]));
        if !magic_ok || !p_ok || !meta_ok {
            return Err(EasyOfficeError::CorruptedContainer(
                "PDF /Perms 무결성 검증에 실패했습니다.".to_string(),
            ));
        }
    }

    Ok(file_key)
}

/// Encrypts a PDF string or stream using AES-256-CBC with random 16-byte IV and PKCS#7 padding.
pub(super) fn aes256_cbc_encrypt_pdf(
    key: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, EasyOfficeError> {
    let mut iv = [0u8; AES_BLOCK_SIZE];
    fill_random(&mut iv)?;
    let pad_len = AES_BLOCK_SIZE - (plaintext.len() % AES_BLOCK_SIZE);
    let ct_len = plaintext.len().checked_add(pad_len).ok_or_else(|| {
        EasyOfficeError::ResourceBudgetExceeded("PDF 암호화 블록 크기 초과".to_string())
    })?;
    let total = AES_BLOCK_SIZE.checked_add(ct_len).ok_or_else(|| {
        EasyOfficeError::ResourceBudgetExceeded("PDF 암호화 출력 크기 초과".to_string())
    })?;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&iv);
    out.extend_from_slice(plaintext);
    out.resize(total, pad_len as u8);
    let enc = Encryptor::<Aes256>::new_from_slices(key, &iv).map_err(|_| {
        EasyOfficeError::CorruptedContainer("PDF AES-256-CBC 암호화 초기화 실패".to_string())
    })?;
    enc.encrypt_padded::<NoPadding>(&mut out[AES_BLOCK_SIZE..], ct_len)
        .map_err(|_| {
            EasyOfficeError::CorruptedContainer("PDF AES-256-CBC 암호화 실패".to_string())
        })?;
    Ok(out)
}

/// Decrypts an ISO 32000-2 AES-256-CBC PDF string or stream (`IV || ciphertext`) with strict PKCS#7 check.
pub(super) fn aes256_cbc_decrypt_pdf(key: &[u8], data: &[u8]) -> Result<Vec<u8>, EasyOfficeError> {
    if data.is_empty() {
        return Ok(Vec::new());
    }
    if data.len() < AES_BLOCK_SIZE * 2 || !data.len().is_multiple_of(AES_BLOCK_SIZE) {
        return Err(EasyOfficeError::CorruptedContainer(
            "암호화된 PDF 스트림/문자열 길이가 유효한 AES-CBC 블록 배수가 아닙니다.".to_string(),
        ));
    }
    let iv = &data[..AES_BLOCK_SIZE];
    let mut buf = data[AES_BLOCK_SIZE..].to_vec();
    let dec = Decryptor::<Aes256>::new_from_slices(key, iv).map_err(|_| {
        EasyOfficeError::CorruptedContainer("PDF AES-256-CBC 복호화 초기화 실패".to_string())
    })?;
    dec.decrypt_padded::<NoPadding>(&mut buf).map_err(|_| {
        EasyOfficeError::CorruptedContainer("PDF AES-256-CBC 복호화 실패".to_string())
    })?;
    let pad_byte = *buf.last().ok_or_else(|| {
        EasyOfficeError::CorruptedContainer("복호화된 PDF 블록이 비어 있습니다.".to_string())
    })?;
    let pad_len = usize::from(pad_byte);
    if pad_len == 0 || pad_len > AES_BLOCK_SIZE || pad_len > buf.len() {
        return Err(EasyOfficeError::CorruptedContainer(
            "암호화된 PDF 데이터의 PKCS#7 패딩이 손상되었습니다.".to_string(),
        ));
    }
    let pad_start = buf.len() - pad_len;
    let mut bad: u8 = 0;
    for &b in &buf[pad_start..] {
        bad |= b ^ pad_byte;
    }
    if bad != 0 {
        return Err(EasyOfficeError::CorruptedContainer(
            "암호화된 PDF 데이터의 PKCS#7 패딩이 일치하지 않습니다.".to_string(),
        ));
    }
    buf.truncate(pad_start);
    Ok(buf)
}
