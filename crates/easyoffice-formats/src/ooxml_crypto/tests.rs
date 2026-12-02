use super::*;
use crate::encrypted_container::is_ole2_offcrypto_encrypted;

fn sample_zip() -> Vec<u8> {
    let mut z = Vec::from(b"PK\x03\x04".as_slice());
    // Multi-segment payload (> 4096 bytes) so segment IV iteration (seg 0, 1, 2) is exercised.
    for i in 0..9000u32 {
        z.push((i % 251) as u8);
    }
    z
}

#[test]
fn agile_encrypt_and_decrypt_roundtrip_multi_segment_and_unicode_password() {
    let zip = sample_zip();
    let pw = "한글비밀번호!2026#🔐";
    let encrypted = encrypt_ooxml_agile(&zip, pw).expect("encrypt");
    assert!(is_ole2_offcrypto_encrypted(&encrypted));
    assert_eq!(decrypt_ooxml(&encrypted, pw).expect("decrypt"), zip);
    assert_eq!(
        decrypt_ooxml(&encrypted, "틀린암호"),
        Err(EasyOfficeError::WrongPassword)
    );
}

#[test]
fn agile_tampered_package_fails_hmac_integrity_closed() {
    let zip = sample_zip();
    let encrypted = encrypt_ooxml_agile(&zip, "secret").expect("encrypt");
    let mut streams = Ole2ContainerCodec::unpack(&encrypted).expect("unpack");
    let pkg = streams
        .iter_mut()
        .find(|s| s.name == "EncryptedPackage")
        .unwrap();
    pkg.data[20] ^= 0x01;
    let tampered = Ole2ContainerCodec::pack(
        &streams
            .into_iter()
            .map(|s| (s.name, s.data))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(matches!(
        decrypt_ooxml(&tampered, "secret"),
        Err(EasyOfficeError::SecurityViolation(_))
    ));
}

#[test]
fn agile_rejects_excessive_spin_count_and_xxe() {
    let zip = sample_zip();
    let enc = encrypt_ooxml_agile_inner(
        &zip, "pw", 10, &[1; 16], &[2; 16], &[3; 32], &[4; 16], &[5; 64],
    )
    .unwrap();
    let mut streams = Ole2ContainerCodec::unpack(&enc).unwrap();
    let info = streams
        .iter_mut()
        .find(|s| s.name == "EncryptionInfo")
        .unwrap();
    let xml = String::from_utf8(info.data[8..].to_vec()).unwrap();
    let bad_spin = xml.replace("spinCount=\"10\"", "spinCount=\"2000000\"");
    let mut new_info = info.data[..8].to_vec();
    new_info.extend_from_slice(bad_spin.as_bytes());
    info.data = new_info;
    let hostile = Ole2ContainerCodec::pack(
        &streams
            .into_iter()
            .map(|s| (s.name, s.data))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(matches!(
        decrypt_ooxml(&hostile, "pw"),
        Err(EasyOfficeError::ResourceBudgetExceeded(_))
    ));
}

#[test]
fn agile_empty_data_integrity_attributes_fail_closed() {
    let zip = sample_zip();
    let enc = encrypt_ooxml_agile_inner(
        &zip, "pw", 10, &[1; 16], &[2; 16], &[3; 32], &[4; 16], &[5; 64],
    )
    .unwrap();
    let mut streams = Ole2ContainerCodec::unpack(&enc).unwrap();
    let info = streams
        .iter_mut()
        .find(|s| s.name == "EncryptionInfo")
        .unwrap();
    let xml = String::from_utf8(info.data[8..].to_vec()).unwrap();
    let start = xml.find("<dataIntegrity ").expect("dataIntegrity tag");
    let end = start + xml[start..].find("/>").expect("closing tag") + 2;
    let stripped = format!(
        "{}<dataIntegrity encryptedHmacKey=\"\" encryptedHmacValue=\"\"/>{}",
        &xml[..start],
        &xml[end..]
    );
    let mut new_info = info.data[..8].to_vec();
    new_info.extend_from_slice(stripped.as_bytes());
    info.data = new_info;
    let hostile = Ole2ContainerCodec::pack(
        &streams
            .into_iter()
            .map(|s| (s.name, s.data))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(
        matches!(
            decrypt_ooxml(&hostile, "pw"),
            Err(EasyOfficeError::CorruptedContainer(_))
        ),
        "present <dataIntegrity> with empty HMAC attributes must fail closed"
    );
}

#[test]
fn agile_omitted_data_integrity_and_tampered_ciphertext_fail_closed() {
    let zip = sample_zip();
    let enc = encrypt_ooxml_agile_inner(
        &zip, "pw", 10, &[1; 16], &[2; 16], &[3; 32], &[4; 16], &[5; 64],
    )
    .unwrap();
    let mut streams = Ole2ContainerCodec::unpack(&enc).unwrap();
    let info = streams
        .iter_mut()
        .find(|s| s.name == "EncryptionInfo")
        .unwrap();
    let xml = String::from_utf8(info.data[8..].to_vec()).unwrap();
    let start = xml.find("<dataIntegrity ").expect("dataIntegrity tag");
    let end = start + xml[start..].find("/>").expect("closing tag") + 2;
    let omitted = format!("{}{}", &xml[..start], &xml[end..]);
    let mut new_info = info.data[..8].to_vec();
    new_info.extend_from_slice(omitted.as_bytes());
    info.data = new_info;

    let untampered_hostile = Ole2ContainerCodec::pack(
        &streams
            .iter()
            .map(|s| (s.name.clone(), s.data.clone()))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(
        matches!(
            decrypt_ooxml(&untampered_hostile, "pw"),
            Err(EasyOfficeError::SecurityViolation(_))
        ),
        "omitted <dataIntegrity> element must fail closed with SecurityViolation"
    );

    // Also tamper EncryptedPackage ciphertext — previously this decrypted unauthenticated bytes.
    let pkg = streams
        .iter_mut()
        .find(|s| s.name == "EncryptedPackage")
        .unwrap();
    let last_block_idx = pkg.data.len() - 1;
    pkg.data[last_block_idx] ^= 0xFF;
    let tampered_hostile = Ole2ContainerCodec::pack(
        &streams
            .into_iter()
            .map(|s| (s.name, s.data))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(
        matches!(
            decrypt_ooxml(&tampered_hostile, "pw"),
            Err(EasyOfficeError::SecurityViolation(_))
        ),
        "tampered payload with omitted <dataIntegrity> must fail closed with SecurityViolation"
    );
}

#[test]
fn agile_zero_spin_count_and_duplicate_data_integrity_fail_closed() {
    let zip = sample_zip();
    let enc = encrypt_ooxml_agile_inner(
        &zip, "pw", 10, &[1; 16], &[2; 16], &[3; 32], &[4; 16], &[5; 64],
    )
    .unwrap();
    let streams = Ole2ContainerCodec::unpack(&enc).unwrap();
    let info_orig = streams.iter().find(|s| s.name == "EncryptionInfo").unwrap();
    let pkg_orig = streams
        .iter()
        .find(|s| s.name == "EncryptedPackage")
        .unwrap();
    let xml = String::from_utf8(info_orig.data[8..].to_vec()).unwrap();

    // spinCount="0" disables key stretching and must fail closed.
    let zero_spin_xml = xml.replace("spinCount=\"10\"", "spinCount=\"0\"");
    let mut zero_info = info_orig.data[..8].to_vec();
    zero_info.extend_from_slice(zero_spin_xml.as_bytes());
    let zero_spin = Ole2ContainerCodec::pack(&[
        ("EncryptionInfo".to_string(), zero_info),
        ("EncryptedPackage".to_string(), pkg_orig.data.clone()),
    ])
    .unwrap();
    assert!(
        matches!(
            decrypt_ooxml(&zero_spin, "pw"),
            Err(EasyOfficeError::SecurityViolation(_))
        ),
        "spinCount=0 must fail closed"
    );

    // Duplicate <dataIntegrity> must fail closed.
    let start = xml.find("<dataIntegrity ").expect("dataIntegrity tag");
    let end = start + xml[start..].find("/>").expect("closing tag") + 2;
    let dup_xml = format!("{}{}{}", &xml[..end], &xml[start..end], &xml[end..]);
    let mut dup_info = info_orig.data[..8].to_vec();
    dup_info.extend_from_slice(dup_xml.as_bytes());
    let dup_container = Ole2ContainerCodec::pack(&[
        ("EncryptionInfo".to_string(), dup_info),
        ("EncryptedPackage".to_string(), pkg_orig.data.clone()),
    ])
    .unwrap();
    assert!(
        matches!(
            decrypt_ooxml(&dup_container, "pw"),
            Err(EasyOfficeError::CorruptedContainer(_))
        ),
        "duplicate <dataIntegrity> must fail closed"
    );
}

#[test]
fn standard_aes128_and_aes256_decrypt_roundtrip() {
    for (alg_id, bits) in [
        (0x660Eu32, 128u32),
        (0x6610u32, 256u32),
        (0u32, 192u32),
        (0u32, 256u32),
    ] {
        let zip = sample_zip();
        let salt = [0x42u8; 16];
        let pw = "StdPass!42";
        let key = standard::derive_standard_key(&salt, pw, (bits / 8) as usize);
        let verifier = *b"0123456789ABCDEF";
        let v_hash = Sha1::digest(verifier);
        let mut enc_v = verifier.to_vec();
        standard::aes_ecb_encrypt_in_place(&key.0, &mut enc_v).unwrap();
        let mut enc_vh = vec![0u8; 32];
        enc_vh[..20].copy_from_slice(&v_hash);
        standard::aes_ecb_encrypt_in_place(&key.0, &mut enc_vh).unwrap();

        let mut header = Vec::new();
        header.extend_from_slice(&0x24u32.to_le_bytes()); // flags
        header.extend_from_slice(&0u32.to_le_bytes()); // sizeExtra
        header.extend_from_slice(&alg_id.to_le_bytes());
        header.extend_from_slice(&0x8004u32.to_le_bytes()); // SHA1
        header.extend_from_slice(&bits.to_le_bytes());
        header.extend_from_slice(&0x18u32.to_le_bytes()); // PROV_RSA_AES
        header.extend_from_slice(&0u32.to_le_bytes());
        header.extend_from_slice(&0u32.to_le_bytes());
        header.extend_from_slice(&0u16.to_le_bytes()); // empty cspName

        let mut enc_info = Vec::new();
        enc_info.extend_from_slice(&3u16.to_le_bytes());
        enc_info.extend_from_slice(&2u16.to_le_bytes());
        enc_info.extend_from_slice(&0x24u32.to_le_bytes());
        enc_info.extend_from_slice(&(header.len() as u32).to_le_bytes());
        enc_info.extend_from_slice(&header);
        enc_info.extend_from_slice(&16u32.to_le_bytes());
        enc_info.extend_from_slice(&salt);
        enc_info.extend_from_slice(&enc_v);
        enc_info.extend_from_slice(&20u32.to_le_bytes());
        enc_info.extend_from_slice(&enc_vh);

        let mut body = pad_zero_to_block(&zip, AES_BLOCK_SIZE);
        standard::aes_ecb_encrypt_in_place(&key.0, &mut body).unwrap();
        let mut enc_pkg = (zip.len() as u64).to_le_bytes().to_vec();
        enc_pkg.extend_from_slice(&body);

        let ole2 = Ole2ContainerCodec::pack(&[
            ("EncryptionInfo".to_string(), enc_info),
            ("EncryptedPackage".to_string(), enc_pkg),
        ])
        .unwrap();
        verify_encrypted_ooxml_container(&ole2).expect("valid standard container passes verify");
        assert_eq!(decrypt_ooxml(&ole2, pw).expect("std decrypt"), zip);
        assert_eq!(
            decrypt_ooxml(&ole2, "wrong"),
            Err(EasyOfficeError::WrongPassword)
        );
    }
}

#[test]
fn verify_encrypted_ooxml_container_rejects_bad_versions_zero_plain_len_and_truncated_blobs() {
    let zip = sample_zip();
    let enc = encrypt_ooxml_agile_inner(
        &zip, "pw", 10, &[1; 16], &[2; 16], &[3; 32], &[4; 16], &[5; 64],
    )
    .unwrap();
    verify_encrypted_ooxml_container(&enc).expect("valid agile container passes verify");

    let streams = Ole2ContainerCodec::unpack(&enc).unwrap();
    let info = streams
        .iter()
        .find(|s| s.name == "EncryptionInfo")
        .unwrap()
        .data
        .clone();
    let pkg = streams
        .iter()
        .find(|s| s.name == "EncryptedPackage")
        .unwrap()
        .data
        .clone();

    // Unsupported version (9.9)
    let mut bad_ver = info.clone();
    bad_ver[0..2].copy_from_slice(&9u16.to_le_bytes());
    bad_ver[2..4].copy_from_slice(&9u16.to_le_bytes());
    let bad_ver_ole2 = Ole2ContainerCodec::pack(&[
        ("EncryptionInfo".to_string(), bad_ver),
        ("EncryptedPackage".to_string(), pkg.clone()),
    ])
    .unwrap();
    assert!(matches!(
        verify_encrypted_ooxml_container(&bad_ver_ole2),
        Err(EasyOfficeError::SecurityViolation(_))
    ));

    // Standard RC4 (no AES flag)
    let mut rc4_info = Vec::new();
    rc4_info.extend_from_slice(&3u16.to_le_bytes());
    rc4_info.extend_from_slice(&2u16.to_le_bytes());
    rc4_info.extend_from_slice(&0x04u32.to_le_bytes());
    rc4_info.extend_from_slice(&[0u8; 80]);
    let rc4_ole2 = Ole2ContainerCodec::pack(&[
        ("EncryptionInfo".to_string(), rc4_info),
        ("EncryptedPackage".to_string(), pkg.clone()),
    ])
    .unwrap();
    assert!(matches!(
        verify_encrypted_ooxml_container(&rc4_ole2),
        Err(EasyOfficeError::SecurityViolation(_))
    ));

    // Declared plain_len == 0 (< ZIP_MAGIC.len())
    let mut zero_pkg = pkg.clone();
    zero_pkg[..8].copy_from_slice(&0u64.to_le_bytes());
    let zero_ole2 = Ole2ContainerCodec::pack(&[
        ("EncryptionInfo".to_string(), info.clone()),
        ("EncryptedPackage".to_string(), zero_pkg),
    ])
    .unwrap();
    assert!(matches!(
        verify_encrypted_ooxml_container(&zero_ole2),
        Err(EasyOfficeError::CorruptedContainer(_))
    ));

    // Truncated / non-block-aligned encryptedHmacKey attribute
    let xml = String::from_utf8(info[8..].to_vec()).unwrap();
    let key_attr = "encryptedHmacKey=\"";
    let key_start = xml.find(key_attr).unwrap() + key_attr.len();
    let key_end = key_start + xml[key_start..].find('"').unwrap();
    let bad_hmac_xml = format!("{}AAAA{}", &xml[..key_start], &xml[key_end..]);
    let mut bad_hmac_info = info[..8].to_vec();
    bad_hmac_info.extend_from_slice(bad_hmac_xml.as_bytes());
    let bad_hmac_ole2 = Ole2ContainerCodec::pack(&[
        ("EncryptionInfo".to_string(), bad_hmac_info),
        ("EncryptedPackage".to_string(), pkg),
    ])
    .unwrap();
    assert!(matches!(
        verify_encrypted_ooxml_container(&bad_hmac_ole2),
        Err(EasyOfficeError::CorruptedContainer(_))
    ));
}

fn repack_agile_xml(enc: &[u8], transform: impl FnOnce(&str) -> String) -> Vec<u8> {
    let streams = Ole2ContainerCodec::unpack(enc).unwrap();
    let info = streams.iter().find(|s| s.name == "EncryptionInfo").unwrap();
    let pkg = streams
        .iter()
        .find(|s| s.name == "EncryptedPackage")
        .unwrap();
    let xml = String::from_utf8(info.data[8..].to_vec()).unwrap();
    let mut new_info = info.data[..8].to_vec();
    new_info.extend_from_slice(transform(&xml).as_bytes());
    Ole2ContainerCodec::pack(&[
        ("EncryptionInfo".to_string(), new_info),
        ("EncryptedPackage".to_string(), pkg.data.clone()),
    ])
    .unwrap()
}

#[test]
fn agile_rejects_attribute_prefix_spoofing_duplicates_nested_encryptor_bad_reserved_and_bad_root() {
    let zip = sample_zip();
    let enc = encrypt_ooxml_agile_inner(
        &zip, "pw", 10, &[1; 16], &[2; 16], &[3; 32], &[4; 16], &[5; 64],
    )
    .unwrap();

    // 1. Certificate keyEncryptor BEFORE or AFTER password keyEncryptor must still succeed.
    let cert_tag = concat!(
        "<keyEncryptor uri=\"http://schemas.microsoft.com/office/2006/keyEncryptor/certificate\">",
        "<c:encryptedKey encryptedKeyValue=\"AAAA\" certVerifier=\"BBBB\"/>",
        "</keyEncryptor>"
    );
    let cert_before = repack_agile_xml(&enc, |xml| {
        xml.replacen("<keyEncryptor ", &format!("{cert_tag}<keyEncryptor "), 1)
    });
    verify_encrypted_ooxml_container(&cert_before).expect("cert before password encryptor");
    assert_eq!(decrypt_ooxml(&cert_before, "pw").unwrap(), zip);

    let cert_after = repack_agile_xml(&enc, |xml| {
        xml.replacen(
            "</keyEncryptors>",
            &format!("{cert_tag}</keyEncryptors>"),
            1,
        )
    });
    verify_encrypted_ooxml_container(&cert_after).expect("cert after password encryptor");
    assert_eq!(decrypt_ooxml(&cert_after, "pw").unwrap(), zip);

    // 2. Attribute prefix spoofing (`xmlns:spinCount="10" spinCount="9999999"`) must NOT bypass bounds.
    let spoofed_spin = repack_agile_xml(&enc, |xml| {
        xml.replace(
            "spinCount=\"10\"",
            "xmlns:spinCount=\"10\" spinCount=\"9999999\"",
        )
    });
    assert!(
        verify_encrypted_ooxml_container(&spoofed_spin).is_err(),
        "xmlns:spinCount must not shadow real spinCount"
    );
    assert!(decrypt_ooxml(&spoofed_spin, "pw").is_err());

    // 3. Duplicate attribute (`spinCount="10" spinCount="9999999"`) must fail closed.
    let dup_attr = repack_agile_xml(&enc, |xml| {
        xml.replace("spinCount=\"10\"", "spinCount=\"10\" spinCount=\"9999999\"")
    });
    assert!(
        matches!(
            verify_encrypted_ooxml_container(&dup_attr),
            Err(EasyOfficeError::CorruptedContainer(_))
        ),
        "duplicate XML attribute on encryptedKey must fail closed"
    );

    // 4. `xmlns:uri` prefix spoofing on `<keyEncryptor>` must not activate password encryptor.
    let spoofed_uri = repack_agile_xml(&enc, |xml| {
        xml.replace(
            &format!("uri=\"{PASSWORD_URI}\""),
            &format!("xmlns:uri=\"{PASSWORD_URI}\" uri=\"http://example.invalid/other\""),
        )
    });
    assert!(
        matches!(
            verify_encrypted_ooxml_container(&spoofed_uri),
            Err(EasyOfficeError::SecurityViolation(_))
        ),
        "xmlns:uri must not spoof keyEncryptor uri"
    );

    // 5. Duplicate password `<keyEncryptor>` must fail closed instead of silently ignoring the second.
    let ke_start = String::from_utf8(
        Ole2ContainerCodec::unpack(&enc)
            .unwrap()
            .into_iter()
            .find(|s| s.name == "EncryptionInfo")
            .unwrap()
            .data[8..]
            .to_vec(),
    )
    .unwrap();
    let ks = ke_start.find("<keyEncryptor ").unwrap();
    let ke = ke_start.find("</keyEncryptor>").unwrap() + "</keyEncryptor>".len();
    let one_ke = &ke_start[ks..ke];
    let dup_pw = repack_agile_xml(&enc, |xml| {
        xml.replacen("</keyEncryptors>", &format!("{one_ke}</keyEncryptors>"), 1)
    });
    assert!(
        matches!(
            verify_encrypted_ooxml_container(&dup_pw),
            Err(EasyOfficeError::CorruptedContainer(_))
        ),
        "duplicate password keyEncryptor must fail closed"
    );

    // 6. Nested `<keyEncryptor>` must fail closed.
    let nested_ke = repack_agile_xml(&enc, |xml| {
        xml.replacen(
            "<p:encryptedKey ",
            "<keyEncryptor uri=\"http://example.invalid/nested\"/><p:encryptedKey ",
            1,
        )
    });
    assert!(
        matches!(
            verify_encrypted_ooxml_container(&nested_ke),
            Err(EasyOfficeError::CorruptedContainer(_))
        ),
        "nested keyEncryptor must fail closed"
    );

    // 7. Corrupted Agile Reserved flags (bytes 4..8 != 0x0000_0040) must fail closed.
    let mut bad_flags_streams = Ole2ContainerCodec::unpack(&enc).unwrap();
    let info_s = bad_flags_streams
        .iter_mut()
        .find(|s| s.name == "EncryptionInfo")
        .unwrap();
    info_s.data[4..8].copy_from_slice(&0u32.to_le_bytes());
    let bad_flags = Ole2ContainerCodec::pack(
        &bad_flags_streams
            .into_iter()
            .map(|s| (s.name, s.data))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(
        matches!(
            verify_encrypted_ooxml_container(&bad_flags),
            Err(EasyOfficeError::CorruptedContainer(_))
        ),
        "Agile Reserved != 0x00000040 must fail closed"
    );

    // 8. Non-`<encryption>` root element must fail closed.
    let bad_root = repack_agile_xml(&enc, |xml| {
        xml.replace("<encryption ", "<evilRoot ")
            .replace("</encryption>", "</evilRoot>")
    });
    assert!(
        matches!(
            verify_encrypted_ooxml_container(&bad_root),
            Err(EasyOfficeError::CorruptedContainer(_))
        ),
        "non-<encryption> root element must fail closed"
    );
}

#[test]
fn standard_header_flags_mismatch_overflow_and_excessive_package_padding_fail_closed() {
    let zip = sample_zip();
    let enc = encrypt_ooxml_agile_inner(
        &zip, "pw", 10, &[1; 16], &[2; 16], &[3; 32], &[4; 16], &[5; 64],
    )
    .unwrap();
    let streams = Ole2ContainerCodec::unpack(&enc).unwrap();
    let agile_info = streams
        .iter()
        .find(|s| s.name == "EncryptionInfo")
        .unwrap()
        .data
        .clone();
    let agile_pkg = streams
        .iter()
        .find(|s| s.name == "EncryptedPackage")
        .unwrap()
        .data
        .clone();

    // 1. Excessive trailing ciphertext beyond one 4096-byte segment must fail closed.
    let mut bloated_pkg = agile_pkg.clone();
    bloated_pkg[..8].copy_from_slice(&16u64.to_le_bytes());
    let bloated_ole2 = Ole2ContainerCodec::pack(&[
        ("EncryptionInfo".to_string(), agile_info),
        ("EncryptedPackage".to_string(), bloated_pkg),
    ])
    .unwrap();
    assert!(
        matches!(
            verify_encrypted_ooxml_container(&bloated_ole2),
            Err(EasyOfficeError::CorruptedContainer(_))
        ),
        "EncryptedPackage with > SEGMENT_SIZE trailing ciphertext must fail closed"
    );

    // 2. Standard EncryptionHeader.Flags mismatch (`fExternal` or missing `fAES`) must fail closed.
    for bad_hdr_flags in [0x0000_0010u32, 0x0000_0004u32, 0x0000_0034u32] {
        let mut header = Vec::new();
        header.extend_from_slice(&bad_hdr_flags.to_le_bytes());
        header.extend_from_slice(&0u32.to_le_bytes());
        header.extend_from_slice(&0x660Eu32.to_le_bytes());
        header.extend_from_slice(&0x8004u32.to_le_bytes());
        header.extend_from_slice(&128u32.to_le_bytes());
        header.extend_from_slice(&0x18u32.to_le_bytes());
        header.extend_from_slice(&0u32.to_le_bytes());
        header.extend_from_slice(&0u32.to_le_bytes());
        header.extend_from_slice(&0u16.to_le_bytes());

        let mut enc_info = Vec::new();
        enc_info.extend_from_slice(&3u16.to_le_bytes());
        enc_info.extend_from_slice(&2u16.to_le_bytes());
        enc_info.extend_from_slice(&0x24u32.to_le_bytes()); // top flags claim AES
        enc_info.extend_from_slice(&(header.len() as u32).to_le_bytes());
        enc_info.extend_from_slice(&header);
        enc_info.extend_from_slice(&16u32.to_le_bytes());
        enc_info.extend_from_slice(&[0u8; 16]);
        enc_info.extend_from_slice(&[0u8; 16]);
        enc_info.extend_from_slice(&20u32.to_le_bytes());
        enc_info.extend_from_slice(&[0u8; 32]);

        let ole2 = Ole2ContainerCodec::pack(&[
            ("EncryptionInfo".to_string(), enc_info),
            ("EncryptedPackage".to_string(), agile_pkg.clone()),
        ])
        .unwrap();
        assert!(
            matches!(
                verify_encrypted_ooxml_container(&ole2),
                Err(EasyOfficeError::SecurityViolation(_))
            ),
            "Standard EncryptionHeader.Flags=0x{bad_hdr_flags:08X} must fail closed"
        );
    }

    // 3. Standard headerSize near u32::MAX must fail closed without overflow/panic.
    for huge_header_size in [u32::MAX, u32::MAX - 11] {
        let mut enc_info = Vec::new();
        enc_info.extend_from_slice(&3u16.to_le_bytes());
        enc_info.extend_from_slice(&2u16.to_le_bytes());
        enc_info.extend_from_slice(&0x24u32.to_le_bytes());
        enc_info.extend_from_slice(&huge_header_size.to_le_bytes());
        enc_info.extend_from_slice(&[0u8; 128]);
        let ole2 = Ole2ContainerCodec::pack(&[
            ("EncryptionInfo".to_string(), enc_info),
            ("EncryptedPackage".to_string(), agile_pkg.clone()),
        ])
        .unwrap();
        assert!(
            matches!(
                verify_encrypted_ooxml_container(&ole2),
                Err(EasyOfficeError::CorruptedContainer(_))
            ),
            "Standard headerSize={huge_header_size} must fail closed"
        );
    }
}
