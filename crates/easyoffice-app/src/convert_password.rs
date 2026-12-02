//! A conversion or save that would drop a password (PD-216). XLSX holds the agile digest and the legacy hash of a
//! sheet, a range or the workbook structure, ODS holds the key; every other format holds none. The engine
//! judges this for every conversion and save, and answers `{"refused":"passwordLoss"}` without writing a file
//! unless the request carries `acceptPasswordLoss: true`, which the page sends after the user agreed.

use crate::convert_structured::{field, invalid, StructuredContent};
use easyoffice_formats::{Credential, DocumentFormat, EasyOfficeError, StrictJsonValue};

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

/// Whether `format` supports OOXML `[MS-OFFCRYPTO]` open-password encryption.
#[inline]
pub(crate) fn format_supports_open_password(format: DocumentFormat) -> bool {
    matches!(
        format,
        DocumentFormat::Docx | DocumentFormat::Xlsx | DocumentFormat::Pptx | DocumentFormat::Ppsx
    )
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
