//! JSON of the two picture frames an element effect carries: `crop` (the part of each side cut away) and `srcPad` (a padded
//! `a:srcRect`). Split from `slide_ext_json.rs` to keep it under the file-size ceiling.

use easyoffice_formats::{
    is_valid_src_pad, EasyOfficeError, RichImageCrop, StrictJsonValue, MAX_CROP_SIDE,
};

use crate::convert_structured::{as_array, as_object, invalid};
use crate::slide_ext_json::num;

/// `crop` of a picture: the part of each side cut away, whole thousandths of a percent; a side past 99%, or sides that leave
/// less than 1% of the picture, refuse the save (Fail-Closed).
pub(crate) fn parse_crop(v: &StrictJsonValue) -> Result<RichImageCrop, EasyOfficeError> {
    let o = as_object(v, "crop")?;
    let side = |key: &str| -> Result<u32, EasyOfficeError> {
        let n = num(o, key)?.unwrap_or(0.0);
        if n.fract() != 0.0 || !(0.0..=f64::from(MAX_CROP_SIDE)).contains(&n) {
            return Err(invalid(format!(
                "그림 자르기 '{key}'는 0~{MAX_CROP_SIDE}의 정수여야 합니다."
            )));
        }
        Ok(n as u32)
    };
    let crop = RichImageCrop {
        left: side("left")?,
        top: side("top")?,
        right: side("right")?,
        bottom: side("bottom")?,
    };
    if crop.is_valid() {
        Ok(crop)
    } else {
        Err(invalid("그림 자르기가 그림을 1% 미만으로 남깁니다."))
    }
}

/// `srcPad` of a picture: `[l, t, r, b]` of a padded `a:srcRect` (some side negative), kept as the file had it. A value
/// outside the limits of [`is_valid_src_pad`] refuses the save (Fail-Closed).
pub(crate) fn parse_src_pad(v: &StrictJsonValue) -> Result<[i32; 4], EasyOfficeError> {
    let items = as_array(v, "srcPad")?;
    let mut rect = [0i32; 4];
    if items.len() != rect.len() {
        return Err(invalid("그림 여백 'srcPad'는 숫자 네 개여야 합니다."));
    }
    for (slot, item) in rect.iter_mut().zip(items) {
        let StrictJsonValue::Number(raw) = item else {
            return Err(invalid("그림 여백 'srcPad'는 숫자 네 개여야 합니다."));
        };
        *slot = raw
            .parse::<i32>()
            .map_err(|_| invalid("그림 여백 'srcPad'는 정수여야 합니다."))?;
    }
    if is_valid_src_pad(rect) {
        Ok(rect)
    } else {
        Err(invalid("그림 여백 'srcPad'가 허용 범위를 벗어났습니다."))
    }
}
