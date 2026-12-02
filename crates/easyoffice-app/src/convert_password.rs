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

/// Whether the request agrees to a password being dropped.
pub(crate) fn accepts_loss(entries: &[(String, StrictJsonValue)]) -> Result<bool, EasyOfficeError> {
    field(entries, ACCEPT_KEY).map_or(Ok(false), |value| {
        value
            .as_bool()
            .ok_or_else(|| invalid(format!("'{ACCEPT_KEY}'는 true/false여야 합니다.")))
    })
}

/// Optional OOXML open password (`[MS-OFFCRYPTO]`). Empty string is treated as absent; leading/trailing
/// whitespace is preserved verbatim because it may be part of a password.
pub(crate) fn open_password(
    entries: &[(String, StrictJsonValue)],
) -> Result<Option<&str>, EasyOfficeError> {
    let Some(value) = field(entries, OPEN_PASSWORD_KEY) else {
        return Ok(None);
    };
    let pw = value
        .as_str()
        .ok_or_else(|| invalid(format!("'{OPEN_PASSWORD_KEY}'는 문자열이어야 합니다.")))?;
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
