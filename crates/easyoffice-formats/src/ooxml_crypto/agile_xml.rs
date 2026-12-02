//! `[MS-OFFCRYPTO]` Agile `EncryptionInfo` XML descriptor parser (`§2.3.4.10`).

use base64::Engine as _;

use super::{
    AgileHash, AES_BLOCK_SIZE, FLAGS_AGILE, MAX_ENCRYPTION_XML_EVENTS, MAX_SALT_BYTES,
    MAX_SPIN_COUNT, MIN_SPIN_COUNT, PASSWORD_URI,
};
use crate::xml_stream::{local_name, unescape_cow, Attrs, XmlEvent, XmlReader};
use crate::{EasyOfficeError, XmlSanitizer};

pub(crate) struct AgileKeyData {
    pub(crate) salt: Vec<u8>,
    pub(crate) block_size: usize,
    pub(crate) key_bits: usize,
    pub(crate) hash_size: usize,
    pub(crate) hash: AgileHash,
}

pub(crate) struct AgileDataIntegrity {
    pub(crate) encrypted_hmac_key: Vec<u8>,
    pub(crate) encrypted_hmac_value: Vec<u8>,
}

pub(crate) struct AgilePasswordKey {
    pub(crate) spin_count: u32,
    pub(crate) salt_size: usize,
    pub(crate) salt: Vec<u8>,
    pub(crate) block_size: usize,
    pub(crate) key_bits: usize,
    pub(crate) hash_size: usize,
    pub(crate) hash: AgileHash,
    pub(crate) encrypted_verifier_hash_input: Vec<u8>,
    pub(crate) encrypted_verifier_hash_value: Vec<u8>,
    pub(crate) encrypted_key_value: Vec<u8>,
}

pub(crate) struct AgileDescriptor {
    pub(crate) key_data: AgileKeyData,
    pub(crate) data_integrity: AgileDataIntegrity,
    pub(crate) password_key: AgilePasswordKey,
}

fn decode_b64_attr(raw: &str, label: &str) -> Result<Vec<u8>, EasyOfficeError> {
    let compact: String = raw.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(compact.as_bytes())
        .map_err(|_| EasyOfficeError::CorruptedContainer(format!("Agile {label} Base64 오류")))
}

fn parse_u32_attr(val: Option<&str>, label: &str) -> Result<u32, EasyOfficeError> {
    val.and_then(|s| s.trim().parse::<u32>().ok())
        .ok_or_else(|| {
            EasyOfficeError::CorruptedContainer(format!("Agile {label} 속성 누락 또는 오류"))
        })
}

fn validate_aes_cbc(
    cipher: &str,
    chaining: &str,
    block_size: usize,
    key_bits: usize,
) -> Result<(), EasyOfficeError> {
    if !cipher.eq_ignore_ascii_case("AES") {
        return Err(EasyOfficeError::SecurityViolation(format!(
            "지원하지 않는 Agile 암호 알고리즘입니다: {cipher}"
        )));
    }
    if !chaining.eq_ignore_ascii_case("ChainingModeCBC") {
        return Err(EasyOfficeError::SecurityViolation(format!(
            "지원하지 않는 Agile 체이닝 모드입니다: {chaining}"
        )));
    }
    if block_size != AES_BLOCK_SIZE || !matches!(key_bits, 128 | 192 | 256) {
        return Err(EasyOfficeError::SecurityViolation(format!(
            "지원하지 않는 Agile AES 파라미터(blockSize={block_size}, keyBits={key_bits})입니다."
        )));
    }
    Ok(())
}

fn reject_duplicate_attrs(attrs: &Attrs<'_>) -> Result<(), EasyOfficeError> {
    let mut seen: Vec<&str> = Vec::new();
    for (k, _) in attrs.iter_raw() {
        if seen.contains(&k) {
            return Err(EasyOfficeError::CorruptedContainer(format!(
                "중복된 Agile XML 속성({k})이 포함되어 있습니다."
            )));
        }
        seen.push(k);
    }
    Ok(())
}

pub(crate) fn parse_agile_xml(xml: &str) -> Result<AgileDescriptor, EasyOfficeError> {
    XmlSanitizer::validate_safe_xml(xml)?;
    let mut reader = XmlReader::with_budget(xml, MAX_ENCRYPTION_XML_EVENTS);
    let mut seen_root = false;
    let mut key_data: Option<AgileKeyData> = None;
    let mut data_integrity: Option<AgileDataIntegrity> = None;
    let mut password_key: Option<AgilePasswordKey> = None;
    let mut in_key_encryptor = false;
    let mut in_password_encryptor = false;

    while let Some(ev) = reader.next_event()? {
        match ev {
            XmlEvent::Start { name, attrs } => {
                let local = local_name(name);
                if !seen_root {
                    if local != "encryption" {
                        return Err(EasyOfficeError::CorruptedContainer(
                            "Agile EncryptionInfo 루트 요소가 encryption이 아닙니다.".to_string(),
                        ));
                    }
                    seen_root = true;
                    continue;
                }
                let attr_map = |wanted: &str| -> Option<String> {
                    attrs
                        .iter_raw()
                        .find(|(k, _)| *k == wanted)
                        .map(|(_, v)| unescape_cow(v).into_owned())
                };
                match local {
                    "keyData" => {
                        reject_duplicate_attrs(&attrs)?;
                        if key_data.is_some() {
                            return Err(EasyOfficeError::CorruptedContainer(
                                "중복된 Agile keyData 요소가 포함되어 있습니다.".to_string(),
                            ));
                        }
                        let salt_size =
                            parse_u32_attr(attr_map("saltSize").as_deref(), "keyData.saltSize")?
                                as usize;
                        let block_size =
                            parse_u32_attr(attr_map("blockSize").as_deref(), "keyData.blockSize")?
                                as usize;
                        let key_bits =
                            parse_u32_attr(attr_map("keyBits").as_deref(), "keyData.keyBits")?
                                as usize;
                        let hash_size =
                            parse_u32_attr(attr_map("hashSize").as_deref(), "keyData.hashSize")?
                                as usize;
                        let cipher = attr_map("cipherAlgorithm").unwrap_or_default();
                        let chaining = attr_map("cipherChaining").unwrap_or_default();
                        let hash_name = attr_map("hashAlgorithm").unwrap_or_default();
                        let salt_b64 = attr_map("saltValue").unwrap_or_default();
                        validate_aes_cbc(&cipher, &chaining, block_size, key_bits)?;
                        let hash = AgileHash::from_name(&hash_name)?;
                        if hash_size != hash.digest_len() {
                            return Err(EasyOfficeError::CorruptedContainer(
                                "Agile keyData.hashSize가 해시 알고리즘과 일치하지 않습니다."
                                    .to_string(),
                            ));
                        }
                        let salt = decode_b64_attr(&salt_b64, "keyData.saltValue")?;
                        if salt.is_empty() || salt.len() > MAX_SALT_BYTES || salt.len() != salt_size
                        {
                            return Err(EasyOfficeError::CorruptedContainer(
                                "Agile keyData.saltValue 크기가 올바르지 않습니다.".to_string(),
                            ));
                        }
                        key_data = Some(AgileKeyData {
                            salt,
                            block_size,
                            key_bits,
                            hash_size,
                            hash,
                        });
                    }
                    "dataIntegrity" => {
                        reject_duplicate_attrs(&attrs)?;
                        if data_integrity.is_some() {
                            return Err(EasyOfficeError::CorruptedContainer(
                                "중복된 Agile dataIntegrity 요소가 포함되어 있습니다.".to_string(),
                            ));
                        }
                        let key_b64 = attr_map("encryptedHmacKey").unwrap_or_default();
                        let val_b64 = attr_map("encryptedHmacValue").unwrap_or_default();
                        if key_b64.is_empty() || val_b64.is_empty() {
                            return Err(EasyOfficeError::CorruptedContainer(
                                "Agile dataIntegrity 속성이 누락되었거나 비어 있습니다."
                                    .to_string(),
                            ));
                        }
                        data_integrity = Some(AgileDataIntegrity {
                            encrypted_hmac_key: decode_b64_attr(&key_b64, "encryptedHmacKey")?,
                            encrypted_hmac_value: decode_b64_attr(&val_b64, "encryptedHmacValue")?,
                        });
                    }
                    "keyEncryptor" => {
                        reject_duplicate_attrs(&attrs)?;
                        if in_key_encryptor {
                            return Err(EasyOfficeError::CorruptedContainer(
                                "중첩된 Agile keyEncryptor 요소가 포함되어 있습니다.".to_string(),
                            ));
                        }
                        in_key_encryptor = true;
                        in_password_encryptor = attr_map("uri").as_deref() == Some(PASSWORD_URI);
                    }
                    "encryptedKey" if in_password_encryptor => {
                        reject_duplicate_attrs(&attrs)?;
                        if password_key.is_some() {
                            return Err(EasyOfficeError::CorruptedContainer(
                                "중복된 Agile 암호 encryptedKey 요소가 포함되어 있습니다."
                                    .to_string(),
                            ));
                        }
                        let spin_count =
                            parse_u32_attr(attr_map("spinCount").as_deref(), "spinCount")?;
                        if spin_count < MIN_SPIN_COUNT {
                            return Err(EasyOfficeError::SecurityViolation(format!(
                                "Agile spinCount({spin_count})가 최소 보안 기준({MIN_SPIN_COUNT}) 미만입니다."
                            )));
                        }
                        if spin_count > MAX_SPIN_COUNT {
                            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                                "Agile spinCount({spin_count})가 보안 상한({MAX_SPIN_COUNT})을 초과했습니다."
                            )));
                        }
                        let salt_size =
                            parse_u32_attr(attr_map("saltSize").as_deref(), "saltSize")? as usize;
                        let block_size =
                            parse_u32_attr(attr_map("blockSize").as_deref(), "blockSize")? as usize;
                        let key_bits =
                            parse_u32_attr(attr_map("keyBits").as_deref(), "keyBits")? as usize;
                        let hash_size =
                            parse_u32_attr(attr_map("hashSize").as_deref(), "hashSize")? as usize;
                        let cipher = attr_map("cipherAlgorithm").unwrap_or_default();
                        let chaining = attr_map("cipherChaining").unwrap_or_default();
                        let hash_name = attr_map("hashAlgorithm").unwrap_or_default();
                        validate_aes_cbc(&cipher, &chaining, block_size, key_bits)?;
                        let hash = AgileHash::from_name(&hash_name)?;
                        if hash_size != hash.digest_len() {
                            return Err(EasyOfficeError::CorruptedContainer(
                                "Agile encryptedKey.hashSize가 해시 알고리즘과 일치하지 않습니다."
                                    .to_string(),
                            ));
                        }
                        let salt = decode_b64_attr(
                            &attr_map("saltValue").unwrap_or_default(),
                            "saltValue",
                        )?;
                        if salt.is_empty() || salt.len() > MAX_SALT_BYTES || salt.len() != salt_size
                        {
                            return Err(EasyOfficeError::CorruptedContainer(
                                "Agile encryptedKey.saltValue 크기가 올바르지 않습니다."
                                    .to_string(),
                            ));
                        }
                        let evhi = decode_b64_attr(
                            &attr_map("encryptedVerifierHashInput").unwrap_or_default(),
                            "encryptedVerifierHashInput",
                        )?;
                        let evhv = decode_b64_attr(
                            &attr_map("encryptedVerifierHashValue").unwrap_or_default(),
                            "encryptedVerifierHashValue",
                        )?;
                        let ekv = decode_b64_attr(
                            &attr_map("encryptedKeyValue").unwrap_or_default(),
                            "encryptedKeyValue",
                        )?;
                        password_key = Some(AgilePasswordKey {
                            spin_count,
                            salt_size,
                            salt,
                            block_size,
                            key_bits,
                            hash_size,
                            hash,
                            encrypted_verifier_hash_input: evhi,
                            encrypted_verifier_hash_value: evhv,
                            encrypted_key_value: ekv,
                        });
                    }
                    _ => {}
                }
            }
            XmlEvent::End(name) => {
                if local_name(name) == "keyEncryptor" {
                    in_key_encryptor = false;
                    in_password_encryptor = false;
                }
            }
            _ => {}
        }
    }

    let key_data = key_data.ok_or_else(|| {
        EasyOfficeError::CorruptedContainer("Agile keyData 요소가 누락되었습니다.".to_string())
    })?;
    let data_integrity = data_integrity.ok_or_else(|| {
        EasyOfficeError::SecurityViolation(
            "Agile dataIntegrity(HMAC 무결성 검증) 요소가 누락된 문서는 열 수 없습니다."
                .to_string(),
        )
    })?;
    let password_key = password_key.ok_or_else(|| {
        EasyOfficeError::SecurityViolation(
            "암호 기반 Agile keyEncryptor가 없는 문서는 열 수 없습니다.".to_string(),
        )
    })?;
    let block_aligned = |buf: &[u8], min_len: usize, block: usize| {
        !buf.is_empty() && buf.len() >= min_len && buf.len().is_multiple_of(block)
    };
    if !block_aligned(
        &data_integrity.encrypted_hmac_key,
        key_data.hash_size,
        key_data.block_size,
    ) || !block_aligned(
        &data_integrity.encrypted_hmac_value,
        key_data.hash_size,
        key_data.block_size,
    ) {
        return Err(EasyOfficeError::CorruptedContainer(
            "Agile dataIntegrity HMAC 블록 크기가 올바르지 않습니다.".to_string(),
        ));
    }
    if !block_aligned(
        &password_key.encrypted_verifier_hash_input,
        password_key.salt_size,
        password_key.block_size,
    ) || !block_aligned(
        &password_key.encrypted_verifier_hash_value,
        password_key.hash_size,
        password_key.block_size,
    ) || !block_aligned(
        &password_key.encrypted_key_value,
        key_data.key_bits / 8,
        password_key.block_size,
    ) {
        return Err(EasyOfficeError::CorruptedContainer(
            "Agile encryptedKey 검증자 또는 키 블록 크기가 올바르지 않습니다.".to_string(),
        ));
    }

    Ok(AgileDescriptor {
        key_data,
        data_integrity,
        password_key,
    })
}

pub(crate) fn parse_agile_info_xml(enc_info: &[u8]) -> Result<AgileDescriptor, EasyOfficeError> {
    if enc_info.len() < 8 {
        return Err(EasyOfficeError::CorruptedContainer(
            "Agile EncryptionInfo 헤더가 8바이트 미만입니다.".to_string(),
        ));
    }
    let reserved = u32::from_le_bytes([enc_info[4], enc_info[5], enc_info[6], enc_info[7]]);
    if reserved != FLAGS_AGILE {
        return Err(EasyOfficeError::CorruptedContainer(format!(
            "Agile EncryptionInfo Reserved 값(0x{reserved:08X})이 규격(0x{FLAGS_AGILE:08X})과 일치하지 않습니다."
        )));
    }
    let xml_bytes = &enc_info[8..];
    let trimmed = match xml_bytes.iter().rposition(|&b| b != 0) {
        Some(last) => &xml_bytes[..=last],
        None => &[],
    };
    if trimmed.contains(&0) {
        return Err(EasyOfficeError::CorruptedContainer(
            "Agile EncryptionInfo XML 내부에 NUL 바이트가 포함되어 있습니다.".to_string(),
        ));
    }
    let xml = std::str::from_utf8(trimmed).map_err(|_| {
        EasyOfficeError::InvalidUtf8(
            "Agile EncryptionInfo XML이 유효한 UTF-8이 아닙니다.".to_string(),
        )
    })?;
    parse_agile_xml(xml)
}
