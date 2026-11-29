//! JSON wire form of the sparklines of a sheet and their move for a row or column edit (PD-406).
//!
//! `"sparklines":{"groups":[{"kind":"line","weight":0.75,"empty":"zero","hidden":false,"markers":false,"high":false,"low":false,
//! "first":false,"last":false,"negative":false,"xAxis":false,"rtl":false,"min":["individual"],"max":["custom",10],
//! "dateAxis":"Sheet1!A1:E1","colors":["376092",...eight],"items":[["Sheet1!B2:F2","G2"],...]}],"kept":["<ext ...>"],"rejected":0}`.
//! `colors` run series, negative, axis, markers, first, last, high, low. A request breaks Fail-Closed at the limits of
//! `sheet_sparkline.rs`; what the page sends is not trusted (a save is checked again by the writer).

use std::fmt::Write;

use easyoffice_formats::{
    valid_data_ref, AxisBound, CellBox, EasyOfficeError, EmptyCells, SheetSparklines, Sparkline,
    SparklineColors, SparklineGroup, SparklineKind, StrictJsonValue, MAX_SPARKLINES_PER_SHEET,
    MAX_SPARKLINE_GROUPS_PER_SHEET,
};
use easyoffice_sheet::axis::rewrite_formula_refs;
use easyoffice_sheet::{shift_boxes, AxisEdit};

const MAX_ROWS: u32 = 1_048_576;
const MAX_COLS: u32 = 16_384;

fn bad(what: &str) -> EasyOfficeError {
    EasyOfficeError::InvalidArgument(format!("스파크라인 JSON이 올바르지 않습니다: {what}"))
}

fn flag(obj: &[(String, StrictJsonValue)], key: &str) -> Result<bool, EasyOfficeError> {
    match StrictJsonValue::get_field(obj, key) {
        None | Some(StrictJsonValue::Null) => Ok(false),
        Some(StrictJsonValue::Bool(b)) => Ok(*b),
        Some(_) => Err(bad(key)),
    }
}

fn finite(v: &StrictJsonValue, what: &str) -> Result<f64, EasyOfficeError> {
    match v {
        StrictJsonValue::Number(text) => text
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or_else(|| bad(what)),
        _ => Err(bad(what)),
    }
}

fn parse_bound(v: Option<&StrictJsonValue>, what: &str) -> Result<AxisBound, EasyOfficeError> {
    let Some(v) = v.filter(|v| !matches!(v, StrictJsonValue::Null)) else {
        return Ok(AxisBound::Individual);
    };
    let list = v.as_array().ok_or_else(|| bad(what))?;
    match (list.first().and_then(StrictJsonValue::as_str), list.get(1)) {
        (Some("individual"), None) => Ok(AxisBound::Individual),
        (Some("group"), None) => Ok(AxisBound::Group),
        (Some("custom"), Some(value)) if list.len() == 2 => {
            Ok(AxisBound::Custom(finite(value, what)?))
        }
        _ => Err(bad(what)),
    }
}

fn parse_colors(v: Option<&StrictJsonValue>) -> Result<SparklineColors, EasyOfficeError> {
    let Some(v) = v.filter(|v| !matches!(v, StrictJsonValue::Null)) else {
        return Ok(SparklineColors::default());
    };
    let list = v
        .as_array()
        .filter(|l| l.len() == 8)
        .ok_or_else(|| bad("colors"))?;
    let mut words = [0u32; 8];
    for (word, item) in words.iter_mut().zip(list) {
        let text = item
            .as_str()
            .filter(|t| t.len() == 6)
            .ok_or_else(|| bad("colors"))?;
        *word = u32::from_str_radix(text, 16)
            .ok()
            .filter(|_| text.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| bad("colors"))?;
    }
    let [series, negative, axis, markers, first, last, high, low] = words;
    Ok(SparklineColors {
        series,
        negative,
        axis,
        markers,
        first,
        last,
        high,
        low,
    })
}

fn parse_item(item: &StrictJsonValue) -> Result<Sparkline, EasyOfficeError> {
    let pair = item
        .as_array()
        .filter(|p| p.len() == 2)
        .ok_or_else(|| bad("items"))?;
    let data = pair[0].as_str().ok_or_else(|| bad("items"))?;
    valid_data_ref(data).ok_or_else(|| bad("data"))?;
    let cell = pair[1]
        .as_str()
        .and_then(CellBox::parse)
        .filter(|b| b.row0 == b.row1 && b.col0 == b.col1)
        .ok_or_else(|| bad("cell"))?;
    Ok(Sparkline {
        data: data.to_string(),
        row: cell.row0,
        col: cell.col0,
    })
}

fn parse_group(
    v: &StrictJsonValue,
    remaining: &mut usize,
) -> Result<SparklineGroup, EasyOfficeError> {
    let obj = v.as_object().ok_or_else(|| bad("groups"))?;
    let kind = StrictJsonValue::get_str(obj, "kind")
        .and_then(SparklineKind::from_json)
        .ok_or_else(|| bad("kind"))?;
    let empty_cells = match StrictJsonValue::get_str(obj, "empty") {
        None => EmptyCells::Zero,
        Some(name) => EmptyCells::from_name(name).ok_or_else(|| bad("empty"))?,
    };
    let line_weight = match StrictJsonValue::get_field(obj, "weight") {
        None | Some(StrictJsonValue::Null) => 0.75,
        Some(n) => finite(n, "weight")?,
    };
    let date_axis = match StrictJsonValue::get_field(obj, "dateAxis") {
        None | Some(StrictJsonValue::Null) => None,
        Some(StrictJsonValue::Str(f)) => {
            valid_data_ref(f).ok_or_else(|| bad("dateAxis"))?;
            Some(f.clone())
        }
        Some(_) => return Err(bad("dateAxis")),
    };
    let items = StrictJsonValue::get_field(obj, "items")
        .and_then(StrictJsonValue::as_array)
        .ok_or_else(|| bad("items"))?;
    if items.len() > *remaining {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "시트 스파크라인 수가 허용 상한({MAX_SPARKLINES_PER_SHEET})을 초과했습니다."
        )));
    }
    *remaining -= items.len();
    Ok(SparklineGroup {
        kind,
        line_weight,
        empty_cells,
        display_hidden: flag(obj, "hidden")?,
        markers: flag(obj, "markers")?,
        high: flag(obj, "high")?,
        low: flag(obj, "low")?,
        first: flag(obj, "first")?,
        last: flag(obj, "last")?,
        negative: flag(obj, "negative")?,
        display_x_axis: flag(obj, "xAxis")?,
        right_to_left: flag(obj, "rtl")?,
        min: parse_bound(StrictJsonValue::get_field(obj, "min"), "min")?,
        max: parse_bound(StrictJsonValue::get_field(obj, "max"), "max")?,
        date_axis,
        colors: parse_colors(StrictJsonValue::get_field(obj, "colors"))?,
        sparklines: items.iter().map(parse_item).collect::<Result<_, _>>()?,
    })
}

/// `sparklines` of a sheet object. Fail-Closed: a count over the limits, a reference that is not a box, a cell outside the sheet or a
/// kept extension that is not one well-formed element refuses the whole request.
pub(crate) fn parse_sparklines(v: &StrictJsonValue) -> Result<SheetSparklines, EasyOfficeError> {
    let obj = v.as_object().ok_or_else(|| bad("sparklines"))?;
    let groups = match StrictJsonValue::get_field(obj, "groups") {
        None | Some(StrictJsonValue::Null) => &[][..],
        Some(list) => list.as_array().ok_or_else(|| bad("groups"))?,
    };
    if groups.len() > MAX_SPARKLINE_GROUPS_PER_SHEET {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "시트 스파크라인 그룹 수가 허용 상한({MAX_SPARKLINE_GROUPS_PER_SHEET})을 초과했습니다."
        )));
    }
    let mut remaining = MAX_SPARKLINES_PER_SHEET;
    let mut out = SheetSparklines {
        groups: groups
            .iter()
            .map(|g| parse_group(g, &mut remaining))
            .collect::<Result<_, _>>()?,
        ..SheetSparklines::default()
    };
    if let Some(kept) =
        StrictJsonValue::get_field(obj, "kept").filter(|v| !matches!(v, StrictJsonValue::Null))
    {
        let list = kept.as_array().ok_or_else(|| bad("kept"))?;
        for item in list {
            out.kept_ext
                .push(item.as_str().ok_or_else(|| bad("kept"))?.to_string());
        }
    }
    if !out.within_bounds(MAX_ROWS, MAX_COLS) {
        return Err(EasyOfficeError::ResourceBudgetExceeded(
            "스파크라인 수·참조·위치·확장 항목이 허용 범위를 초과했습니다.".to_string(),
        ));
    }
    Ok(out)
}

fn push_bound(out: &mut String, key: &str, bound: AxisBound) {
    match bound {
        AxisBound::Individual => {}
        AxisBound::Group => {
            let _ = write!(out, ",\"{key}\":[\"group\"]");
        }
        AxisBound::Custom(value) => {
            let _ = write!(out, ",\"{key}\":[\"custom\",{value}]");
        }
    }
}

/// The JSON of `sparklines`; the empty text for a sheet with none.
pub(crate) fn sparklines_json(s: &SheetSparklines) -> String {
    let mut out = String::new();
    write_sparklines_json(&mut out, s);
    out
}

pub(crate) fn write_sparklines_json(out: &mut String, s: &SheetSparklines) {
    out.push_str("{\"groups\":[");
    for (i, g) in s.groups.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"kind\":\"{}\",\"weight\":{},\"empty\":\"{}\"",
            g.kind.json_name(),
            g.line_weight,
            g.empty_cells.name()
        );
        for (key, on) in [
            ("hidden", g.display_hidden),
            ("markers", g.markers),
            ("high", g.high),
            ("low", g.low),
            ("first", g.first),
            ("last", g.last),
            ("negative", g.negative),
            ("xAxis", g.display_x_axis),
            ("rtl", g.right_to_left),
        ] {
            if on {
                let _ = write!(out, ",\"{key}\":true");
            }
        }
        push_bound(out, "min", g.min);
        push_bound(out, "max", g.max);
        if let Some(axis) = &g.date_axis {
            let _ = write!(out, ",\"dateAxis\":{}", json_str(axis));
        }
        let c = &g.colors;
        let _ = write!(
            out,
            ",\"colors\":[\"{:06x}\",\"{:06x}\",\"{:06x}\",\"{:06x}\",\"{:06x}\",\"{:06x}\",\"{:06x}\",\"{:06x}\"],\"items\":[",
            c.series, c.negative, c.axis, c.markers, c.first, c.last, c.high, c.low
        );
        for (j, item) in g.sparklines.iter().enumerate() {
            if j > 0 {
                out.push(',');
            }
            let _ = write!(
                out,
                "[{},\"{}\"]",
                json_str(&item.data),
                CellBox::cell(item.row, item.col).to_a1()
            );
        }
        out.push_str("]}");
    }
    out.push_str("],\"kept\":[");
    for (i, xml) in s.kept_ext.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&json_str(xml));
    }
    let _ = write!(out, "],\"rejected\":{}}}", s.rejected);
}

fn json_str(text: &str) -> String {
    StrictJsonValue::Str(text.to_string()).to_json_string()
}

/// The sparklines of the sheet `own` after an `edit` of the same sheet: the cell of each sparkline and the cells it reads move with the
/// rule of a formula; a sparkline whose cell or data goes with a deletion is dropped, and so is a group left with none.
pub(crate) fn shift_sparklines(s: &SheetSparklines, own: &str, edit: &AxisEdit) -> SheetSparklines {
    let mut next = s.clone();
    for group in &mut next.groups {
        group.sparklines.retain_mut(|item| {
            let Some(cell) = shift_boxes(&[CellBox::cell(item.row, item.col)], edit, false)
                .first()
                .copied()
            else {
                return false;
            };
            (item.row, item.col) = (cell.row0, cell.col0);
            moved_ref(&item.data, own, own, edit)
                .map(|data| item.data = data)
                .is_some()
        });
        if let Some(axis) = group.date_axis.take() {
            group.date_axis = moved_ref(&axis, own, own, edit);
        }
    }
    next.groups.retain(|g| !g.sparklines.is_empty());
    next
}

/// `text` after an `edit` of `target` when it is held by the sheet `own`; `None` when the edit deletes what it names.
pub(crate) fn moved_ref(text: &str, own: &str, target: &str, edit: &AxisEdit) -> Option<String> {
    match rewrite_formula_refs(text, own, target, edit, false) {
        None => Some(text.to_string()),
        Some(moved) if moved.contains("#REF!") || valid_data_ref(&moved).is_none() => None,
        Some(moved) => Some(moved),
    }
}

/// `sparklineRefs`: `{ "Sheet": [[group, item, "data"], ...] }`, the data of the sparklines of the sheets other than the edited one that
/// read the edited sheet. Answers the same shape with the moved data, `null` for the data a deletion took.
pub(crate) fn shift_other_refs(
    v: &StrictJsonValue,
    edited: &str,
    edit: &AxisEdit,
) -> Result<String, EasyOfficeError> {
    let sheets = v.as_object().ok_or_else(|| bad("sparklineRefs"))?;
    if sheets.len() > 256 {
        return Err(bad("sparklineRefs"));
    }
    let mut total = 0usize;
    let mut out = String::from("{");
    for (i, (name, list)) in sheets.iter().enumerate() {
        let list = list.as_array().ok_or_else(|| bad("sparklineRefs"))?;
        total += list.len();
        if total > MAX_SPARKLINES_PER_SHEET {
            return Err(bad("sparklineRefs"));
        }
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{}:[", json_str(name));
        for (j, item) in list.iter().enumerate() {
            let triple = item
                .as_array()
                .filter(|t| t.len() == 3)
                .ok_or_else(|| bad("sparklineRefs"))?;
            let data = triple[2]
                .as_str()
                .filter(|d| valid_data_ref(d).is_some())
                .ok_or_else(|| bad("sparklineRefs"))?;
            let (group, at) = (
                triple[0].as_u64().ok_or_else(|| bad("sparklineRefs"))?,
                triple[1].as_u64().ok_or_else(|| bad("sparklineRefs"))?,
            );
            if j > 0 {
                out.push(',');
            }
            match moved_ref(data, name, edited, edit) {
                Some(moved) => {
                    let _ = write!(out, "[{group},{at},{}]", json_str(&moved));
                }
                None => {
                    let _ = write!(out, "[{group},{at},null]");
                }
            }
        }
        out.push(']');
    }
    out.push('}');
    Ok(out)
}

#[cfg(test)]
#[path = "sheet_sparkline_json_tests.rs"]
mod tests;
