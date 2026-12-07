//! A conversion or save that would drop a password (PD-216). XLSX holds the agile digest and the legacy hash of a
//! sheet, a range or the workbook structure, ODS holds the key; every other format holds none. The engine
//! judges this for every conversion and save, and answers `{"refused":"passwordLoss"}` without writing a file
//! unless the request carries `acceptPasswordLoss: true`, which the page sends after the user agreed.

use crate::convert_structured::{field, invalid, StructuredContent};
use easyoffice_formats::{
    Credential, DecodedDocument, DocumentFormat, EasyOfficeError, RichSlideDeck, SheetStyling,
    StrictJsonValue, UniversalFormatConverter,
};

/// The answer of a conversion that was refused for a password it would drop.
pub(crate) const REFUSED_PASSWORD_LOSS: &str = "{\"refused\":\"passwordLoss\"}";

const ACCEPT_KEY: &str = "acceptPasswordLoss";
const OPEN_PASSWORD_KEY: &str = "openPassword";
const SAVE_PASSWORD_KEY: &str = "savePassword";

/// Whether the request agrees to a password being dropped.
pub(crate) fn accepts_loss(entries: &[(String, StrictJsonValue)]) -> Result<bool, EasyOfficeError> {
    field(entries, ACCEPT_KEY).map_or(Ok(false), |value| {
        value
            .as_bool()
            .ok_or_else(|| invalid(format!("'{ACCEPT_KEY}'는 true/false여야 합니다.")))
    })
}

fn optional_bounded_password<'a>(
    entries: &'a [(String, StrictJsonValue)],
    key: &str,
) -> Result<Option<&'a str>, EasyOfficeError> {
    let Some(value) = field(entries, key) else {
        return Ok(None);
    };
    let pw = value
        .as_str()
        .ok_or_else(|| invalid(format!("'{key}'는 문자열이어야 합니다.")))?;
    if pw.is_empty() {
        return Ok(None);
    }
    if pw.len() > easyoffice_formats::ooxml_crypto::MAX_PASSWORD_BYTES {
        return Err(EasyOfficeError::InvalidArgument(format!(
            "암호 길이가 허용 상한({}바이트)을 초과했습니다.",
            easyoffice_formats::ooxml_crypto::MAX_PASSWORD_BYTES
        )));
    }
    Ok(Some(pw))
}

/// Optional OOXML open password (`[MS-OFFCRYPTO]`). Empty string is treated as absent; leading/trailing
/// whitespace is preserved verbatim because it may be part of a password.
pub(crate) fn open_password(
    entries: &[(String, StrictJsonValue)],
) -> Result<Option<&str>, EasyOfficeError> {
    optional_bounded_password(entries, OPEN_PASSWORD_KEY)
}

/// Optional OOXML output password (`savePassword`) for `action == "convert"`.
pub(crate) fn save_password(
    entries: &[(String, StrictJsonValue)],
) -> Result<Option<&str>, EasyOfficeError> {
    optional_bounded_password(entries, SAVE_PASSWORD_KEY)
}

/// Whether `format` supports document open-password encryption (OOXML `[MS-OFFCRYPTO]` or ISO 32000-2 PDF AES-256).
#[inline]
pub(crate) fn format_supports_open_password(format: DocumentFormat) -> bool {
    matches!(
        format,
        DocumentFormat::Docx
            | DocumentFormat::Xlsx
            | DocumentFormat::Pptx
            | DocumentFormat::Ppsx
            | DocumentFormat::Pdf
    )
}

/// Encrypts `bytes` with the format's open-password handler (ISO 32000-2 AES-256 for PDF, Agile for OOXML).
pub(crate) fn encrypt_for_format(
    format: DocumentFormat,
    bytes: &[u8],
    password: &str,
) -> Result<Vec<u8>, EasyOfficeError> {
    if format == DocumentFormat::Pdf {
        easyoffice_formats::encrypt_pdf_aes256(bytes, password)
    } else {
        easyoffice_formats::encrypt_ooxml_agile(bytes, password)
    }
}

/// Decrypts `bytes` with the format's open-password handler for post-encryption verification.
pub(crate) fn decrypt_for_format(
    format: DocumentFormat,
    bytes: &[u8],
    password: &str,
) -> Result<Vec<u8>, EasyOfficeError> {
    if format == DocumentFormat::Pdf {
        easyoffice_formats::decrypt_pdf(bytes, password)
    } else {
        easyoffice_formats::decrypt_ooxml(bytes, password)
    }
}

pub(crate) struct DecodedWithPassword {
    pub(crate) decoded: DecodedDocument,
    pub(crate) styling: Vec<(String, SheetStyling)>,
    pub(crate) slide_deck: Option<RichSlideDeck>,
    pub(crate) was_encrypted: bool,
    pub(crate) decrypted_pdf: Option<Vec<u8>>,
}

pub(crate) enum PasswordDecodeOutcome {
    Decoded(Box<DecodedWithPassword>),
    PromptJson(&'static str),
}

const PASSWORD_REQUIRED_JSON: &str = "{\"status\":\"PASSWORD_REQUIRED\",\"encrypted\":true}";
const WRONG_PASSWORD_JSON: &str =
    "{\"status\":\"WRONG_PASSWORD\",\"encrypted\":true,\"message\":\"암호가 올바르지 않습니다.\"}";

/// Decodes a source document, prompting for an open password when OOXML or AES-256 PDF is encrypted.
pub(crate) fn decode_source_with_password(
    bytes: &[u8],
    source_hint: Option<&str>,
    open_pw: Option<&str>,
) -> Result<PasswordDecodeOutcome, EasyOfficeError> {
    if let Some(pw) = open_pw {
        if easyoffice_formats::is_pdf_encrypted(bytes) {
            return match easyoffice_formats::decrypt_pdf(bytes, pw) {
                Ok(plain) => {
                    let (decoded, styling, slide_deck) =
                        UniversalFormatConverter::decode_rich_full(&plain, source_hint)?;
                    Ok(PasswordDecodeOutcome::Decoded(Box::new(
                        DecodedWithPassword {
                            decoded,
                            styling,
                            slide_deck,
                            was_encrypted: true,
                            decrypted_pdf: Some(plain),
                        },
                    )))
                }
                Err(EasyOfficeError::WrongPassword) => {
                    Ok(PasswordDecodeOutcome::PromptJson(WRONG_PASSWORD_JSON))
                }
                Err(err) => Err(err),
            };
        }
    }
    match UniversalFormatConverter::decode_rich_full_with_password(bytes, source_hint, open_pw) {
        Ok((decoded, styling, slide_deck, was_encrypted)) => Ok(PasswordDecodeOutcome::Decoded(
            Box::new(DecodedWithPassword {
                decoded,
                styling,
                slide_deck,
                was_encrypted,
                decrypted_pdf: None,
            }),
        )),
        Err(
            EasyOfficeError::EncryptedDocumentUnsupported(_)
            | EasyOfficeError::EncryptedOoxmlUnknownKind,
        ) if open_pw.is_none()
            && (easyoffice_formats::encrypted_container::is_ole2_offcrypto_encrypted(bytes)
                || (easyoffice_formats::is_pdf_encrypted(bytes)
                    && easyoffice_formats::verify_encrypted_pdf_structure(bytes).is_ok())) =>
        {
            Ok(PasswordDecodeOutcome::PromptJson(PASSWORD_REQUIRED_JSON))
        }
        Err(EasyOfficeError::WrongPassword) => {
            Ok(PasswordDecodeOutcome::PromptJson(WRONG_PASSWORD_JSON))
        }
        Err(err) => Err(err),
    }
}

/// Whether writing `content` as `format` drops either a sheet/workbook protection password or an
/// active document open password.
pub(crate) fn password_lost_with_open_password(
    content: &StructuredContent,
    format: DocumentFormat,
    has_open_password: bool,
) -> bool {
    (has_open_password && !format_supports_open_password(format)) || password_lost(content, format)
}

/// Whether writing `content` as `format` drops a password: a credential of a sheet, of an allowed range or
/// of the workbook that the format cannot hold. A protection without a password loses nothing worth asking.
pub(crate) fn password_lost(content: &StructuredContent, format: DocumentFormat) -> bool {
    let StructuredContent::Workbook(_, stylings) = content else {
        return false;
    };
    let holds = |credential: &Credential| match format {
        DocumentFormat::Xlsx => credential.fits_xlsx(),
        DocumentFormat::Ods => credential.fits_ods(),
        _ => credential.is_none(),
    };
    stylings.iter().any(|styling| {
        styling.protect.iter().any(|sheet| {
            !holds(&sheet.credential) || sheet.ranges.iter().any(|range| !holds(&range.credential))
        }) || styling
            .workbook_protect
            .iter()
            .any(|book| !holds(&book.credential))
    })
}

#[cfg(test)]
mod tests {
    use crate::EasyOfficeIpcRouter;
    use easyoffice_formats::{
        base64_codec, DocumentFormat, UniversalDocumentModel, UniversalFormatConverter,
    };

    #[test]
    fn convert_action_refuses_dropping_save_password_on_non_ooxml_target_and_rejects_oversized() {
        let model = UniversalDocumentModel {
            title: "테스트".to_string(),
            paragraphs: vec!["본문".to_string()],
            tables: Vec::new(),
            sheet_cells: Vec::new(),
            slides: Vec::new(),
            official_agency: None,
        };
        let docx = UniversalFormatConverter::encode(&model, DocumentFormat::Docx).unwrap();
        let b64 = base64_codec::encode(&docx);

        let payload_refuse = format!(
            "{{\"action\":\"convert\",\"fileName\":\"a.docx\",\"sourceBase64\":\"{b64}\",\"targetFormat\":\"odt\",\"savePassword\":\"secret123\"}}"
        );
        let resp = EasyOfficeIpcRouter::dispatch("convert_document_format", &payload_refuse)
            .expect("convert response");
        assert!(
            resp.contains("\"refused\":\"passwordLoss\""),
            "expected passwordLoss refusal when savePassword targets non-OOXML without acceptPasswordLoss, got: {resp}"
        );

        let oversized = "x".repeat(easyoffice_formats::ooxml_crypto::MAX_PASSWORD_BYTES + 1);
        let payload_big = format!(
            "{{\"action\":\"convert\",\"fileName\":\"a.docx\",\"sourceBase64\":\"{b64}\",\"targetFormat\":\"docx\",\"savePassword\":\"{oversized}\"}}"
        );
        let err = EasyOfficeIpcRouter::dispatch("convert_document_format", &payload_big);
        assert!(err.is_err(), "oversized savePassword must fail closed");
    }
}
