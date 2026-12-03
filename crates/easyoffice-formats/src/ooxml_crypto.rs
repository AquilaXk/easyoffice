//! `[MS-OFFCRYPTO]` OOXML encryption and decryption (Agile AES-128/192/256 CBC + SHA-1/256/384/512
//! and Standard AES-128/192/256 ECB + SHA-1) wrapped in an OLE2 CFBF container.
//!
//! Security invariants (Fail-Closed):
//! - Reuses [`Ole2ContainerCodec`] and [`Ole2SecurityGuard`] for FAT loop and sector bounds.
//! - Caps `spinCount` at [`MAX_SPIN_COUNT`] (1,000,000), `EncryptionInfo` at 64 KiB, XML events at 2,048,
//!   password length at 1,024 UTF-8 bytes, and package size at [`FormatDetector::MAX_PAYLOAD_BYTES`].
//! - Rejects DTD/XXE via [`XmlSanitizer::validate_safe_xml`], compares password verifiers and HMACs
//!   in constant time via `subtle::ConstantTimeEq`, and zeroes sensitive key buffers on drop.

mod agile_xml;
mod standard;

use aes::{Aes128, Aes192, Aes256};
use base64::Engine as _;
use cbc::cipher::{
    block_padding::NoPadding, BlockModeDecrypt, BlockModeEncrypt, KeyInit, KeyIvInit,
};
use cbc::{Decryptor, Encryptor};
use hmac::{Hmac, Mac};
use sha1::{Digest as _, Sha1};
use sha2::{Sha256, Sha384, Sha512};
use subtle::ConstantTimeEq;

use crate::{EasyOfficeError, FormatDetector, Ole2ContainerCodec};
use agile_xml::parse_agile_info_xml;

pub const MAX_PASSWORD_BYTES: usize = 1_024;
pub const MIN_SPIN_COUNT: u32 = 1;
pub const MAX_SPIN_COUNT: u32 = 1_000_000;
const AGILE_DEFAULT_SPIN_COUNT: u32 = 100_000;
const MAX_ENCRYPTION_INFO_BYTES: usize = 64 * 1024;
pub(crate) const MAX_ENCRYPTION_XML_EVENTS: usize = 2_048;
pub(crate) const MAX_SALT_BYTES: usize = 64;
pub(crate) const AES_BLOCK_SIZE: usize = 16;
const SEGMENT_SIZE: usize = 4_096;

const VERSION_AGILE_MAJOR: u16 = 4;
const VERSION_AGILE_MINOR: u16 = 4;
pub(crate) const FLAGS_AGILE: u32 = 0x0000_0040;

const BLK_VERIFIER_HASH_INPUT: [u8; 8] = [0xFE, 0xA7, 0xD2, 0x76, 0x3B, 0x4B, 0x9E, 0x79];
const BLK_VERIFIER_HASH_VALUE: [u8; 8] = [0xD7, 0xAA, 0x0F, 0x6D, 0x30, 0x61, 0x34, 0x4E];
const BLK_ENCRYPTED_KEY_VALUE: [u8; 8] = [0x14, 0x6E, 0x0B, 0xE7, 0xAB, 0xAC, 0xD0, 0xD6];
const BLK_HMAC_KEY: [u8; 8] = [0x5F, 0xB2, 0xAD, 0x01, 0x0C, 0xB9, 0xE1, 0xF6];
const BLK_HMAC_VALUE: [u8; 8] = [0xA0, 0x67, 0x7F, 0x02, 0xB2, 0x2C, 0x84, 0x33];

pub(crate) const PASSWORD_URI: &str =
    "http://schemas.microsoft.com/office/2006/keyEncryptor/password";

pub(crate) struct ZeroizingBuf(pub(crate) Vec<u8>);

impl Drop for ZeroizingBuf {
    fn drop(&mut self) {
        for b in &mut self.0 {
            // Volatile zero prevents the compiler from eliding secret erasure on drop.
            unsafe {
                std::ptr::write_volatile(b, 0);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AgileHash {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl AgileHash {
    pub(crate) fn from_name(raw: &str) -> Result<Self, EasyOfficeError> {
        if raw.eq_ignore_ascii_case("SHA1") || raw.eq_ignore_ascii_case("SHA-1") {
            Ok(Self::Sha1)
        } else if raw.eq_ignore_ascii_case("SHA256") || raw.eq_ignore_ascii_case("SHA-256") {
            Ok(Self::Sha256)
        } else if raw.eq_ignore_ascii_case("SHA384") || raw.eq_ignore_ascii_case("SHA-384") {
            Ok(Self::Sha384)
        } else if raw.eq_ignore_ascii_case("SHA512") || raw.eq_ignore_ascii_case("SHA-512") {
            Ok(Self::Sha512)
        } else {
            Err(EasyOfficeError::SecurityViolation(format!(
                "지원하지 않는 Agile 해시 알고리즘입니다: {raw}"
            )))
        }
    }

    pub(crate) fn digest_len(self) -> usize {
        match self {
            Self::Sha1 => 20,
            Self::Sha256 => 32,
            Self::Sha384 => 48,
            Self::Sha512 => 64,
        }
    }

    fn digest_parts(self, a: &[u8], b: &[u8]) -> Vec<u8> {
        match self {
            Self::Sha1 => {
                // nosemgrep: insecure-hashes ECMA-376 암호화 헤더가 SHA-1을 지정하므로 열 때 같은 알고리즘이어야 파일이 풀린다
                let mut h = Sha1::new();
                h.update(a);
                h.update(b);
                h.finalize().to_vec()
            }
            Self::Sha256 => {
                let mut h = Sha256::new();
                h.update(a);
                h.update(b);
                h.finalize().to_vec()
            }
            Self::Sha384 => {
                let mut h = Sha384::new();
                h.update(a);
                h.update(b);
                h.finalize().to_vec()
            }
            Self::Sha512 => {
                let mut h = Sha512::new();
                h.update(a);
                h.update(b);
                h.finalize().to_vec()
            }
        }
    }

    fn hmac(self, key: &[u8], data: &[u8]) -> Result<Vec<u8>, EasyOfficeError> {
        let err = || EasyOfficeError::CorruptedContainer("HMAC 초기화 실패".to_string());
        match self {
            Self::Sha1 => {
                let mut m = <Hmac<Sha1> as KeyInit>::new_from_slice(key).map_err(|_| err())?;
                m.update(data);
                Ok(m.finalize().into_bytes().to_vec())
            }
            Self::Sha256 => {
                let mut m = <Hmac<Sha256> as KeyInit>::new_from_slice(key).map_err(|_| err())?;
                m.update(data);
                Ok(m.finalize().into_bytes().to_vec())
            }
            Self::Sha384 => {
                let mut m = <Hmac<Sha384> as KeyInit>::new_from_slice(key).map_err(|_| err())?;
                m.update(data);
                Ok(m.finalize().into_bytes().to_vec())
            }
            Self::Sha512 => {
                let mut m = <Hmac<Sha512> as KeyInit>::new_from_slice(key).map_err(|_| err())?;
                m.update(data);
                Ok(m.finalize().into_bytes().to_vec())
            }
        }
    }
}

pub(crate) fn password_utf16le(password: &str) -> ZeroizingBuf {
    let mut out = ZeroizingBuf(Vec::with_capacity(password.len().saturating_mul(2)));
    for unit in password.encode_utf16() {
        out.0.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

fn validate_password_len(password: &str) -> Result<(), EasyOfficeError> {
    if password.len() > MAX_PASSWORD_BYTES {
        return Err(EasyOfficeError::InvalidArgument(format!(
            "암호 길이가 허용 상한({MAX_PASSWORD_BYTES}바이트)을 초과했습니다."
        )));
    }
    Ok(())
}

fn pad_or_trunc_36(src: &[u8], target: usize) -> Vec<u8> {
    let mut out = vec![0x36u8; target];
    let n = src.len().min(target);
    out[..n].copy_from_slice(&src[..n]);
    out
}

fn pad_zero_to_block(src: &[u8], block_size: usize) -> Vec<u8> {
    let rem = src.len() % block_size;
    let total = if rem == 0 {
        src.len()
    } else {
        src.len() + (block_size - rem)
    };
    let mut out = vec![0u8; total];
    out[..src.len()].copy_from_slice(src);
    out
}

fn agile_iv(hash: AgileHash, salt: &[u8], block_key: Option<&[u8]>, block_size: usize) -> Vec<u8> {
    match block_key {
        None => pad_or_trunc_36(salt, block_size),
        Some(bk) => {
            let h = hash.digest_parts(salt, bk);
            pad_or_trunc_36(&h, block_size)
        }
    }
}

fn agile_hash_password(
    hash: AgileHash,
    salt: &[u8],
    password: &str,
    spin_count: u32,
) -> ZeroizingBuf {
    let pw = password_utf16le(password);
    let mut h = ZeroizingBuf(hash.digest_parts(salt, &pw.0));
    for iter in 0..spin_count {
        let next = hash.digest_parts(&iter.to_le_bytes(), &h.0);
        h = ZeroizingBuf(next);
    }
    h
}

fn agile_derive_key_from_h(
    hash: AgileHash,
    h_spin: &[u8],
    block_key: &[u8],
    key_bytes: usize,
) -> ZeroizingBuf {
    let h_final = ZeroizingBuf(hash.digest_parts(h_spin, block_key));
    ZeroizingBuf(pad_or_trunc_36(&h_final.0, key_bytes))
}

fn aes_cbc_decrypt(key: &[u8], iv: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, EasyOfficeError> {
    if iv.len() != AES_BLOCK_SIZE || !ciphertext.len().is_multiple_of(AES_BLOCK_SIZE) {
        return Err(EasyOfficeError::CorruptedContainer(
            "AES-CBC 입력 크기 또는 IV 길이가 올바르지 않습니다.".to_string(),
        ));
    }
    let mut buf = ciphertext.to_vec();
    match key.len() {
        16 => Decryptor::<Aes128>::new_from_slices(key, iv)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-128-CBC 초기화 실패".to_string())
            })?
            .decrypt_padded::<NoPadding>(&mut buf)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-128-CBC 복호화 실패".to_string())
            })?,
        24 => Decryptor::<Aes192>::new_from_slices(key, iv)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-192-CBC 초기화 실패".to_string())
            })?
            .decrypt_padded::<NoPadding>(&mut buf)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-192-CBC 복호화 실패".to_string())
            })?,
        32 => Decryptor::<Aes256>::new_from_slices(key, iv)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-256-CBC 초기화 실패".to_string())
            })?
            .decrypt_padded::<NoPadding>(&mut buf)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-256-CBC 복호화 실패".to_string())
            })?,
        _ => {
            return Err(EasyOfficeError::SecurityViolation(
                "지원하지 않는 AES 키 길이입니다.".to_string(),
            ));
        }
    };
    Ok(buf)
}

fn aes_cbc_encrypt(key: &[u8], iv: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, EasyOfficeError> {
    if iv.len() != AES_BLOCK_SIZE || !plaintext.len().is_multiple_of(AES_BLOCK_SIZE) {
        return Err(EasyOfficeError::InvalidArgument(
            "AES-CBC 평문 크기 또는 IV 길이가 올바르지 않습니다.".to_string(),
        ));
    }
    let mut buf = plaintext.to_vec();
    let len = buf.len();
    match key.len() {
        16 => Encryptor::<Aes128>::new_from_slices(key, iv)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-128-CBC 초기화 실패".to_string())
            })?
            .encrypt_padded::<NoPadding>(&mut buf, len)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-128-CBC 암호화 실패".to_string())
            })?,
        24 => Encryptor::<Aes192>::new_from_slices(key, iv)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-192-CBC 초기화 실패".to_string())
            })?
            .encrypt_padded::<NoPadding>(&mut buf, len)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-192-CBC 암호화 실패".to_string())
            })?,
        32 => Encryptor::<Aes256>::new_from_slices(key, iv)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-256-CBC 초기화 실패".to_string())
            })?
            .encrypt_padded::<NoPadding>(&mut buf, len)
            .map_err(|_| {
                EasyOfficeError::CorruptedContainer("AES-256-CBC 암호화 실패".to_string())
            })?,
        _ => {
            return Err(EasyOfficeError::SecurityViolation(
                "지원하지 않는 AES 키 길이입니다.".to_string(),
            ));
        }
    };
    Ok(buf)
}

pub(crate) fn validate_encrypted_package_header(
    enc_pkg: &[u8],
    block_size: usize,
) -> Result<(usize, &[u8]), EasyOfficeError> {
    if enc_pkg.len() < 8 {
        return Err(EasyOfficeError::CorruptedContainer(
            "EncryptedPackage 크기가 8바이트 미만입니다.".to_string(),
        ));
    }
    let declared_u64 = u64::from_le_bytes(enc_pkg[..8].try_into().expect("8-byte size"));
    let plain_len =
        usize::try_from(declared_u64).map_err(|_| EasyOfficeError::PayloadTooLarge {
            actual: usize::MAX,
            max: FormatDetector::MAX_PAYLOAD_BYTES,
        })?;
    if plain_len > FormatDetector::MAX_PAYLOAD_BYTES {
        return Err(EasyOfficeError::PayloadTooLarge {
            actual: plain_len,
            max: FormatDetector::MAX_PAYLOAD_BYTES,
        });
    }
    let ciphertext = &enc_pkg[8..];
    if plain_len < FormatDetector::ZIP_MAGIC.len()
        || plain_len > ciphertext.len()
        || !ciphertext.len().is_multiple_of(block_size)
        || ciphertext.len() - plain_len > SEGMENT_SIZE
    {
        return Err(EasyOfficeError::CorruptedContainer(
            "EncryptedPackage 크기와 블록 정렬이 일치하지 않습니다.".to_string(),
        ));
    }
    Ok((plain_len, ciphertext))
}

fn decrypt_agile(
    enc_info: &[u8],
    enc_pkg: &[u8],
    password: &str,
) -> Result<Vec<u8>, EasyOfficeError> {
    let desc = parse_agile_info_xml(enc_info)?;
    let pk = &desc.password_key;
    let kd = &desc.key_data;

    let h_spin = agile_hash_password(pk.hash, &pk.salt, password, pk.spin_count);
    let pw_iv = agile_iv(pk.hash, &pk.salt, None, pk.block_size);
    let pw_key_bytes = pk.key_bits / 8;

    let k_vhi = agile_derive_key_from_h(pk.hash, &h_spin.0, &BLK_VERIFIER_HASH_INPUT, pw_key_bytes);
    let k_vhv = agile_derive_key_from_h(pk.hash, &h_spin.0, &BLK_VERIFIER_HASH_VALUE, pw_key_bytes);
    let decrypted_vhi = ZeroizingBuf(aes_cbc_decrypt(
        &k_vhi.0,
        &pw_iv,
        &pk.encrypted_verifier_hash_input,
    )?);
    let decrypted_vhv = ZeroizingBuf(aes_cbc_decrypt(
        &k_vhv.0,
        &pw_iv,
        &pk.encrypted_verifier_hash_value,
    )?);
    if decrypted_vhi.0.len() < pk.salt_size || decrypted_vhv.0.len() < pk.hash_size {
        return Err(EasyOfficeError::CorruptedContainer(
            "Agile 암호 검증자 크기가 부족합니다.".to_string(),
        ));
    }
    let expected_vhv = pk.hash.digest_parts(&decrypted_vhi.0[..pk.salt_size], &[]);
    if !bool::from(
        expected_vhv
            .as_slice()
            .ct_eq(&decrypted_vhv.0[..pk.hash_size]),
    ) {
        return Err(EasyOfficeError::WrongPassword);
    }

    let k_ekv = agile_derive_key_from_h(pk.hash, &h_spin.0, &BLK_ENCRYPTED_KEY_VALUE, pw_key_bytes);
    let raw_secret = ZeroizingBuf(aes_cbc_decrypt(&k_ekv.0, &pw_iv, &pk.encrypted_key_value)?);
    let secret_len = kd.key_bits / 8;
    if raw_secret.0.len() < secret_len {
        return Err(EasyOfficeError::CorruptedContainer(
            "Agile 비밀 키 길이가 부족합니다.".to_string(),
        ));
    }
    let secret_key = ZeroizingBuf(raw_secret.0[..secret_len].to_vec());

    let di = &desc.data_integrity;
    let iv_hk = agile_iv(kd.hash, &kd.salt, Some(&BLK_HMAC_KEY), kd.block_size);
    let iv_hv = agile_iv(kd.hash, &kd.salt, Some(&BLK_HMAC_VALUE), kd.block_size);
    let dec_hk = ZeroizingBuf(aes_cbc_decrypt(
        &secret_key.0,
        &iv_hk,
        &di.encrypted_hmac_key,
    )?);
    let dec_hv = ZeroizingBuf(aes_cbc_decrypt(
        &secret_key.0,
        &iv_hv,
        &di.encrypted_hmac_value,
    )?);
    if dec_hk.0.len() < kd.hash_size || dec_hv.0.len() < kd.hash_size {
        return Err(EasyOfficeError::CorruptedContainer(
            "Agile 무결성 HMAC 크기가 부족합니다.".to_string(),
        ));
    }
    let computed = kd.hash.hmac(&dec_hk.0[..kd.hash_size], enc_pkg)?;
    if !bool::from(computed.as_slice().ct_eq(&dec_hv.0[..kd.hash_size])) {
        return Err(EasyOfficeError::SecurityViolation(
            "암호화된 OOXML 패키지 무결성 검증(HMAC)에 실패했습니다.".to_string(),
        ));
    }

    let (plain_len, ciphertext) = validate_encrypted_package_header(enc_pkg, kd.block_size)?;

    let mut plain = Vec::with_capacity(ciphertext.len());
    for (seg_idx, chunk) in ciphertext.chunks(SEGMENT_SIZE).enumerate() {
        let seg_u32 = u32::try_from(seg_idx).map_err(|_| {
            EasyOfficeError::ResourceBudgetExceeded("암호화 세그먼트 인덱스 오버플로".to_string())
        })?;
        let iv = agile_iv(
            kd.hash,
            &kd.salt,
            Some(&seg_u32.to_le_bytes()),
            kd.block_size,
        );
        let dec = aes_cbc_decrypt(&secret_key.0, &iv, chunk)?;
        plain.extend_from_slice(&dec);
    }
    plain.truncate(plain_len);
    if !plain.starts_with(&FormatDetector::ZIP_MAGIC) {
        return Err(EasyOfficeError::CorruptedContainer(
            "복호화된 OOXML 컨테이너에 ZIP 시그니처가 없습니다.".to_string(),
        ));
    }
    Ok(plain)
}

struct OffcryptoStreams {
    enc_info: Vec<u8>,
    enc_pkg: Vec<u8>,
    ver_major: u16,
    ver_minor: u16,
}

fn unpack_offcrypto_streams(ole2_bytes: &[u8]) -> Result<OffcryptoStreams, EasyOfficeError> {
    if ole2_bytes.is_empty() {
        return Err(EasyOfficeError::EmptyPayload);
    }
    if ole2_bytes.len() > FormatDetector::MAX_PAYLOAD_BYTES {
        return Err(EasyOfficeError::PayloadTooLarge {
            actual: ole2_bytes.len(),
            max: FormatDetector::MAX_PAYLOAD_BYTES,
        });
    }
    let streams = Ole2ContainerCodec::unpack(ole2_bytes)?;
    let mut enc_info: Option<Vec<u8>> = None;
    let mut enc_pkg: Option<Vec<u8>> = None;
    for stream in streams {
        if enc_info.is_none() && stream.name.eq_ignore_ascii_case("EncryptionInfo") {
            enc_info = Some(stream.data);
        } else if enc_pkg.is_none() && stream.name.eq_ignore_ascii_case("EncryptedPackage") {
            enc_pkg = Some(stream.data);
        }
    }
    let enc_info = enc_info.ok_or_else(|| {
        EasyOfficeError::CorruptedContainer("OLE2 EncryptionInfo 스트림이 없습니다.".to_string())
    })?;
    let enc_pkg = enc_pkg.ok_or_else(|| {
        EasyOfficeError::CorruptedContainer("OLE2 EncryptedPackage 스트림이 없습니다.".to_string())
    })?;

    if enc_info.len() < 8 {
        return Err(EasyOfficeError::CorruptedContainer(
            "EncryptionInfo 헤더가 8바이트 미만입니다.".to_string(),
        ));
    }
    if enc_info.len() > MAX_ENCRYPTION_INFO_BYTES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "EncryptionInfo 크기({})가 보안 상한({MAX_ENCRYPTION_INFO_BYTES})을 초과했습니다.",
            enc_info.len()
        )));
    }
    if enc_pkg.len() > FormatDetector::MAX_PAYLOAD_BYTES {
        return Err(EasyOfficeError::PayloadTooLarge {
            actual: enc_pkg.len(),
            max: FormatDetector::MAX_PAYLOAD_BYTES,
        });
    }
    let ver_major = u16::from_le_bytes([enc_info[0], enc_info[1]]);
    let ver_minor = u16::from_le_bytes([enc_info[2], enc_info[3]]);
    Ok(OffcryptoStreams {
        enc_info,
        enc_pkg,
        ver_major,
        ver_minor,
    })
}

/// Structurally verifies an `[MS-OFFCRYPTO]` OLE2-wrapped encrypted OOXML container without
/// requiring the document password (for Fail-Closed save verification): validates OLE2 CFBF
/// structure, root `EncryptionInfo` and `EncryptedPackage` presence/bounds, Agile XML safety and
/// required `<dataIntegrity>`/algorithm/spinCount bounds (or Standard AES header bounds), and
/// `EncryptedPackage` declared length and block alignment.
pub fn verify_encrypted_ooxml_container(ole2_bytes: &[u8]) -> Result<(), EasyOfficeError> {
    let streams = unpack_offcrypto_streams(ole2_bytes)?;
    match (streams.ver_major, streams.ver_minor) {
        (VERSION_AGILE_MAJOR, VERSION_AGILE_MINOR) => {
            let desc = parse_agile_info_xml(&streams.enc_info)?;
            validate_encrypted_package_header(&streams.enc_pkg, desc.key_data.block_size)?;
            Ok(())
        }
        (2..=4, 2) => {
            standard::parse_standard_header(&streams.enc_info)?;
            validate_encrypted_package_header(&streams.enc_pkg, AES_BLOCK_SIZE)?;
            Ok(())
        }
        _ => Err(EasyOfficeError::SecurityViolation(format!(
            "지원하지 않는 [MS-OFFCRYPTO] 버전({}.{})입니다.",
            streams.ver_major, streams.ver_minor
        ))),
    }
}

/// Decrypts an `[MS-OFFCRYPTO]` OLE2-wrapped OOXML file (Agile or Standard encryption) into raw ZIP bytes.
pub fn decrypt_ooxml(ole2_bytes: &[u8], password: &str) -> Result<Vec<u8>, EasyOfficeError> {
    validate_password_len(password)?;
    let streams = unpack_offcrypto_streams(ole2_bytes)?;
    match (streams.ver_major, streams.ver_minor) {
        (VERSION_AGILE_MAJOR, VERSION_AGILE_MINOR) => {
            decrypt_agile(&streams.enc_info, &streams.enc_pkg, password)
        }
        (2..=4, 2) => standard::decrypt_standard(&streams.enc_info, &streams.enc_pkg, password),
        _ => Err(EasyOfficeError::SecurityViolation(format!(
            "지원하지 않는 [MS-OFFCRYPTO] 버전({}.{})입니다.",
            streams.ver_major, streams.ver_minor
        ))),
    }
}

/// Encrypts raw OOXML ZIP bytes (`.docx`/`.xlsx`/`.pptx`/`.ppsx`) into an `[MS-OFFCRYPTO]`
/// Agile AES-256-CBC + SHA-512 (100,000 spins) OLE2 container.
pub fn encrypt_ooxml_agile(zip_bytes: &[u8], password: &str) -> Result<Vec<u8>, EasyOfficeError> {
    let mut key_data_salt = [0u8; 16];
    let mut password_salt = [0u8; 16];
    let mut secret_key = ZeroizingBuf(vec![0u8; 32]);
    let mut verifier_input = ZeroizingBuf(vec![0u8; 16]);
    let mut hmac_key = ZeroizingBuf(vec![0u8; 64]);
    let rand_err = |_| EasyOfficeError::SecurityViolation("CSPRNG 난수 생성 실패".to_string());
    getrandom::fill(&mut key_data_salt).map_err(rand_err)?;
    getrandom::fill(&mut password_salt).map_err(rand_err)?;
    getrandom::fill(&mut secret_key.0).map_err(rand_err)?;
    getrandom::fill(&mut verifier_input.0).map_err(rand_err)?;
    getrandom::fill(&mut hmac_key.0).map_err(rand_err)?;

    let secret_arr: &[u8; 32] = secret_key.0.as_slice().try_into().expect("32-byte key");
    let verifier_arr: &[u8; 16] = verifier_input
        .0
        .as_slice()
        .try_into()
        .expect("16-byte verifier");
    let hmac_arr: &[u8; 64] = hmac_key.0.as_slice().try_into().expect("64-byte hmac key");

    encrypt_ooxml_agile_inner(
        zip_bytes,
        password,
        AGILE_DEFAULT_SPIN_COUNT,
        &key_data_salt,
        &password_salt,
        secret_arr,
        verifier_arr,
        hmac_arr,
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "Agile encryption helper accepts pre-generated cryptographic salt, key, verifier, and HMAC buffers explicitly"
)]
fn encrypt_ooxml_agile_inner(
    zip_bytes: &[u8],
    password: &str,
    spin_count: u32,
    key_data_salt: &[u8; 16],
    password_salt: &[u8; 16],
    secret_key: &[u8; 32],
    verifier_input: &[u8; 16],
    hmac_key: &[u8; 64],
) -> Result<Vec<u8>, EasyOfficeError> {
    if zip_bytes.is_empty() {
        return Err(EasyOfficeError::EmptyPayload);
    }
    if zip_bytes.len() > FormatDetector::MAX_PAYLOAD_BYTES {
        return Err(EasyOfficeError::PayloadTooLarge {
            actual: zip_bytes.len(),
            max: FormatDetector::MAX_PAYLOAD_BYTES,
        });
    }
    if !zip_bytes.starts_with(&FormatDetector::ZIP_MAGIC) {
        return Err(EasyOfficeError::InvalidArgument(
            "OOXML 암호화 입력은 ZIP 컨테이너여야 합니다.".to_string(),
        ));
    }
    if password.is_empty() {
        return Err(EasyOfficeError::InvalidArgument(
            "암호는 비어 있을 수 없습니다.".to_string(),
        ));
    }
    if !(MIN_SPIN_COUNT..=MAX_SPIN_COUNT).contains(&spin_count) {
        return Err(EasyOfficeError::InvalidArgument(format!(
            "spinCount({spin_count})는 {MIN_SPIN_COUNT}..={MAX_SPIN_COUNT} 범위여야 합니다."
        )));
    }
    validate_password_len(password)?;

    let hash = AgileHash::Sha512;
    let padded_len = zip_bytes.len().div_ceil(AES_BLOCK_SIZE) * AES_BLOCK_SIZE;
    let mut enc_pkg = Vec::with_capacity(8 + padded_len);
    enc_pkg.extend_from_slice(&(zip_bytes.len() as u64).to_le_bytes());

    for (seg_idx, chunk) in zip_bytes.chunks(SEGMENT_SIZE).enumerate() {
        let seg_u32 = u32::try_from(seg_idx).map_err(|_| {
            EasyOfficeError::ResourceBudgetExceeded("암호화 세그먼트 인덱스 오버플로".to_string())
        })?;
        let padded = pad_zero_to_block(chunk, AES_BLOCK_SIZE);
        let iv = agile_iv(
            hash,
            key_data_salt,
            Some(&seg_u32.to_le_bytes()),
            AES_BLOCK_SIZE,
        );
        let ct = aes_cbc_encrypt(secret_key, &iv, &padded)?;
        enc_pkg.extend_from_slice(&ct);
    }

    let hmac_val = hash.hmac(hmac_key, &enc_pkg)?;
    let iv_hk = agile_iv(hash, key_data_salt, Some(&BLK_HMAC_KEY), AES_BLOCK_SIZE);
    let iv_hv = agile_iv(hash, key_data_salt, Some(&BLK_HMAC_VALUE), AES_BLOCK_SIZE);
    let enc_hmac_key = aes_cbc_encrypt(secret_key, &iv_hk, hmac_key)?;
    let enc_hmac_val = aes_cbc_encrypt(secret_key, &iv_hv, &hmac_val)?;

    let h_spin = agile_hash_password(hash, password_salt, password, spin_count);
    let pw_iv = agile_iv(hash, password_salt, None, AES_BLOCK_SIZE);
    let k_vhi = agile_derive_key_from_h(hash, &h_spin.0, &BLK_VERIFIER_HASH_INPUT, 32);
    let k_vhv = agile_derive_key_from_h(hash, &h_spin.0, &BLK_VERIFIER_HASH_VALUE, 32);
    let k_ekv = agile_derive_key_from_h(hash, &h_spin.0, &BLK_ENCRYPTED_KEY_VALUE, 32);

    let vhi_hash = hash.digest_parts(verifier_input, &[]);
    let enc_vhi = aes_cbc_encrypt(&k_vhi.0, &pw_iv, verifier_input)?;
    let enc_vhv = aes_cbc_encrypt(&k_vhv.0, &pw_iv, &vhi_hash)?;
    let enc_key_val = aes_cbc_encrypt(&k_ekv.0, &pw_iv, secret_key)?;

    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let xml = format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>",
            "<encryption xmlns=\"http://schemas.microsoft.com/office/2006/encryption\" ",
            "xmlns:p=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\" ",
            "xmlns:c=\"http://schemas.microsoft.com/office/2006/keyEncryptor/certificate\">",
            "<keyData saltSize=\"16\" blockSize=\"16\" keyBits=\"256\" hashSize=\"64\" ",
            "cipherAlgorithm=\"AES\" cipherChaining=\"ChainingModeCBC\" hashAlgorithm=\"SHA512\" ",
            "saltValue=\"{kd_salt}\"/>",
            "<dataIntegrity encryptedHmacKey=\"{ehk}\" encryptedHmacValue=\"{ehv}\"/>",
            "<keyEncryptors><keyEncryptor uri=\"{uri}\">",
            "<p:encryptedKey spinCount=\"{spin}\" saltSize=\"16\" blockSize=\"16\" keyBits=\"256\" hashSize=\"64\" ",
            "cipherAlgorithm=\"AES\" cipherChaining=\"ChainingModeCBC\" hashAlgorithm=\"SHA512\" ",
            "saltValue=\"{pw_salt}\" encryptedVerifierHashInput=\"{evhi}\" ",
            "encryptedVerifierHashValue=\"{evhv}\" encryptedKeyValue=\"{ekv}\"/>",
            "</keyEncryptor></keyEncryptors></encryption>"
        ),
        kd_salt = b64(key_data_salt),
        ehk = b64(&enc_hmac_key),
        ehv = b64(&enc_hmac_val),
        uri = PASSWORD_URI,
        spin = spin_count,
        pw_salt = b64(password_salt),
        evhi = b64(&enc_vhi),
        evhv = b64(&enc_vhv),
        ekv = b64(&enc_key_val),
    );

    let mut enc_info = Vec::with_capacity(8 + xml.len());
    enc_info.extend_from_slice(&VERSION_AGILE_MAJOR.to_le_bytes());
    enc_info.extend_from_slice(&VERSION_AGILE_MINOR.to_le_bytes());
    enc_info.extend_from_slice(&FLAGS_AGILE.to_le_bytes());
    enc_info.extend_from_slice(xml.as_bytes());

    Ole2ContainerCodec::pack(&[
        ("EncryptionInfo".to_string(), enc_info),
        ("EncryptedPackage".to_string(), enc_pkg),
    ])
}

#[cfg(test)]
mod tests;
