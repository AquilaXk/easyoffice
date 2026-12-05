//! JSON wire form of the scenarios and data tables of a sheet (PD-464), the `whatIf` key of a sheet's layout.
//!
//! `"whatIf":{"scenarios":[{"name","locked","hidden","user","comment","cells":[{"ref":"A1","value":"250"}]}],
//! "dataTables":[{"top","left","bottom","right","rowInput":"B1","colInput":"A1"}]}`. A data table's box is what the person selected
//! (headers included, zero-based, closed); the file keeps the result area inside it. The limits are those of `sheet_whatif.rs`;
//! what the page sends is not trusted (Fail-Closed).

use std::fmt::Write;

use easyoffice_formats::{
    CellBox, EasyOfficeError, ScenarioCell, SheetDataTable, SheetScenario, SheetStyling,
    SheetWhatIf, StrictJsonValue, MAX_DATA_TABLES, MAX_DATA_TABLE_CELLS, MAX_SCENARIOS,
    MAX_SCENARIO_CELLS, MAX_SHEET_DATA_TABLE_CELLS, MAX_WHATIF_TEXT_CHARS,
};
use easyoffice_sheet::{shift_boxes, AxisEdit, PackedCellCoordinate};

type Entries = [(String, StrictJsonValue)];

fn bad(what: &str) -> EasyOfficeError {
    EasyOfficeError::InvalidArgument(format!("가상 분석 JSON이 올바르지 않습니다: {what}"))
}

fn text(obj: &Entries, key: &str) -> Result<String, EasyOfficeError> {
    match StrictJsonValue::get_field(obj, key) {
        None | Some(StrictJsonValue::Null) => Ok(String::new()),
        Some(StrictJsonValue::Str(s))
            if s.chars().count() <= MAX_WHATIF_TEXT_CHARS && !s.contains('\0') =>
        {
            Ok(s.clone())
        }
        Some(_) => Err(bad(key)),
    }
}

fn flag(obj: &Entries, key: &str) -> Result<bool, EasyOfficeError> {
    match StrictJsonValue::get_field(obj, key) {
        None | Some(StrictJsonValue::Null) => Ok(false),
        Some(StrictJsonValue::Bool(b)) => Ok(*b),
        Some(_) => Err(bad(key)),
    }
}

fn index(obj: &Entries, key: &str) -> Result<u32, EasyOfficeError> {
    StrictJsonValue::get_field(obj, key)
        .and_then(StrictJsonValue::as_u64)
        .filter(|n| *n < u64::from(PackedCellCoordinate::MAX_ROWS))
        .map(|n| n as u32)
        .ok_or_else(|| bad(key))
}

fn cell(a1: &str) -> Result<(u32, u32), EasyOfficeError> {
    let at = PackedCellCoordinate::parse_a1(a1.trim()).map_err(|_| bad("ref"))?;
    Ok((at.row(), at.col()))
}

fn input(obj: &Entries, key: &str) -> Result<Option<String>, EasyOfficeError> {
    let value = text(obj, key)?;
    if value.is_empty() {
        return Ok(None);
    }
    cell(&value)?;
    Ok(Some(value))
}

fn array<'a>(
    obj: &'a Entries,
    key: &str,
    max: usize,
) -> Result<&'a [StrictJsonValue], EasyOfficeError> {
    match StrictJsonValue::get_field(obj, key) {
        None | Some(StrictJsonValue::Null) => Ok(&[]),
        Some(v) => v
            .as_array()
            .filter(|a| a.len() <= max)
            .ok_or_else(|| bad(key)),
    }
}

fn parse_scenario(item: &StrictJsonValue) -> Result<SheetScenario, EasyOfficeError> {
    let obj = item.as_object().ok_or_else(|| bad("scenarios"))?;
    let name = text(obj, "name")?;
    if name.is_empty() {
        return Err(bad("name"));
    }
    let mut cells = Vec::new();
    for c in array(obj, "cells", MAX_SCENARIO_CELLS)? {
        let c = c.as_object().ok_or_else(|| bad("cells"))?;
        let (row, col) = cell(&text(c, "ref")?)?;
        cells.push(ScenarioCell {
            row,
            col,
            value: text(c, "value")?,
        });
    }
    Ok(SheetScenario {
        name,
        locked: flag(obj, "locked")?,
        hidden: flag(obj, "hidden")?,
        user: text(obj, "user")?,
        comment: text(obj, "comment")?,
        cells,
    })
}

fn parse_data_table(item: &StrictJsonValue) -> Result<SheetDataTable, EasyOfficeError> {
    let obj = item.as_object().ok_or_else(|| bad("dataTables"))?;
    let (top, left, bottom, right) = (
        index(obj, "top")?,
        index(obj, "left")?,
        index(obj, "bottom")?,
        index(obj, "right")?,
    );
    if bottom <= top || right <= left || right >= PackedCellCoordinate::MAX_COLS {
        return Err(bad("dataTables"));
    }
    let table = SheetDataTable {
        first_row: top + 1,
        first_col: left + 1,
        last_row: bottom,
        last_col: right,
        row_input: input(obj, "rowInput")?,
        col_input: input(obj, "colInput")?,
    };
    if (table.row_input.is_none() && table.col_input.is_none())
        || table.cells() > MAX_DATA_TABLE_CELLS
    {
        return Err(bad("dataTables"));
    }
    Ok(table)
}

/// Reads the `whatIf` of a sheet object into `styling`.
pub(crate) fn parse_what_if(
    v: &StrictJsonValue,
    styling: &mut SheetStyling,
) -> Result<(), EasyOfficeError> {
    let obj = v.as_object().ok_or_else(|| bad("whatIf"))?;
    styling.what_if = SheetWhatIf {
        scenarios: array(obj, "scenarios", MAX_SCENARIOS)?
            .iter()
            .map(parse_scenario)
            .collect::<Result<_, _>>()?,
        data_tables: array(obj, "dataTables", MAX_DATA_TABLES)?
            .iter()
            .map(parse_data_table)
            .collect::<Result<_, _>>()?,
        rejected: 0,
    };
    // One F9 computes every table of the sheet, so the sheet has one total, as a file does.
    let total: u64 = styling
        .what_if
        .data_tables
        .iter()
        .map(SheetDataTable::cells)
        .sum();
    if total > MAX_SHEET_DATA_TABLE_CELLS {
        return Err(bad("dataTables"));
    }
    Ok(())
}

/// The place a cell reads after `edit`; `None` when the edit deletes it.
fn shifted_cell(row: u32, col: u32, edit: &AxisEdit) -> Option<(u32, u32)> {
    let moved = shift_boxes(&[CellBox::cell(row, col)], edit, false);
    moved.first().map(|b| (b.row0, b.col0))
}

fn shifted_input(a1: &Option<String>, edit: &AxisEdit) -> Result<Option<String>, ()> {
    let Some(text) = a1 else { return Ok(None) };
    let (row, col) = cell(text).map_err(|_| ())?;
    let (row, col) = shifted_cell(row, col, edit).ok_or(())?;
    Ok(Some(CellBox::cell(row, col).to_a1()))
}

/// The box the person selected (headers included), as the table keeps it: the result area plus the header row and column.
fn whole_box(t: &SheetDataTable) -> Option<CellBox> {
    Some(CellBox {
        row0: t.first_row.checked_sub(1)?,
        col0: t.first_col.checked_sub(1)?,
        row1: t.last_row,
        col1: t.last_col,
    })
}

fn shifted_table(t: &SheetDataTable, edit: &AxisEdit) -> Option<SheetDataTable> {
    // The box the person selected, headers included, moves as one range. The header row (the values, or the formulas of a
    // one-variable table across) and the header column (the values or formulas down, and a two-variable table's corner) must both
    // survive: with one of them deleted the old first result row or column would read as the header and F9 would write over it.
    // An input cell that the edit deletes takes the table too, and so does a table the edit grows past the limit of one table.
    let whole = whole_box(t)?;
    let header_row = CellBox {
        row1: whole.row0,
        ..whole
    };
    let header_col = CellBox {
        col1: whole.col0,
        ..whole
    };
    if shift_boxes(&[header_row], edit, false).is_empty()
        || shift_boxes(&[header_col], edit, false).is_empty()
    {
        return None;
    }
    let moved = *shift_boxes(&[whole], edit, false).first()?;
    if moved.row1 <= moved.row0 || moved.col1 <= moved.col0 {
        return None;
    }
    let moved_table = SheetDataTable {
        first_row: moved.row0 + 1,
        first_col: moved.col0 + 1,
        last_row: moved.row1,
        last_col: moved.col1,
        row_input: shifted_input(&t.row_input, edit).ok()?,
        col_input: shifted_input(&t.col_input, edit).ok()?,
    };
    (moved_table.cells() <= MAX_DATA_TABLE_CELLS).then_some(moved_table)
}

/// Whether a block edit (`edit.cross`) cuts across the box of a table: the engine's structure edit refuses it, as it does for the
/// tables and the filter, because part of the table would move and part would stay.
pub(crate) fn straddles_a_table(w: &SheetWhatIf, edit: &AxisEdit) -> bool {
    w.data_tables
        .iter()
        .filter_map(whole_box)
        .any(|b| edit.straddles_box(&b))
}

fn shifted_scenario(s: &SheetScenario, edit: &AxisEdit) -> Option<SheetScenario> {
    // A scenario with a changing cell that the edit deletes is dropped whole: it would no longer describe the same values.
    let cells = s
        .cells
        .iter()
        .map(|c| {
            shifted_cell(c.row, c.col, edit).map(|(row, col)| ScenarioCell {
                row,
                col,
                value: c.value.clone(),
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(SheetScenario { cells, ..s.clone() })
}

/// The scenarios and data tables of a sheet after a row or column edit of that sheet: positions follow the cells, and what the edit
/// breaks (a deleted changing cell, input cell or table box) is dropped.
pub(crate) fn shift_what_if(w: &SheetWhatIf, edit: &AxisEdit) -> SheetWhatIf {
    SheetWhatIf {
        scenarios: w
            .scenarios
            .iter()
            .filter_map(|s| shifted_scenario(s, edit))
            .collect(),
        data_tables: within_sheet_total(
            w.data_tables
                .iter()
                .filter_map(|t| shifted_table(t, edit))
                .collect(),
        ),
        rejected: 0,
    }
}

/// The tables in order while their result cells stay within the total of one sheet; the later ones go, so what is kept parses again.
fn within_sheet_total(tables: Vec<SheetDataTable>) -> Vec<SheetDataTable> {
    let mut total = 0;
    tables
        .into_iter()
        .filter(|t| {
            total += t.cells();
            total <= MAX_SHEET_DATA_TABLE_CELLS
        })
        .collect()
}

fn push_str(out: &mut String, s: &str) {
    out.push('"');
    crate::EasyOfficeIpcRouter::escape_json_into(out, s);
    out.push('"');
}

/// The `whatIf` value of a sheet (the caller writes the key).
pub(crate) fn write_what_if_json(out: &mut String, w: &SheetWhatIf) {
    out.push_str("{\"scenarios\":[");
    for (i, s) in w.scenarios.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"name\":");
        push_str(out, &s.name);
        let _ = write!(
            out,
            ",\"locked\":{},\"hidden\":{},\"user\":",
            s.locked, s.hidden
        );
        push_str(out, &s.user);
        out.push_str(",\"comment\":");
        push_str(out, &s.comment);
        out.push_str(",\"cells\":[");
        for (k, c) in s.cells.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            let at = PackedCellCoordinate::new(c.row, c.col)
                .map_or_else(|_| String::new(), PackedCellCoordinate::to_a1);
            out.push_str("{\"ref\":");
            push_str(out, &at);
            out.push_str(",\"value\":");
            push_str(out, &c.value);
            out.push('}');
        }
        out.push_str("]}");
    }
    out.push_str("],\"dataTables\":[");
    for (i, t) in w.data_tables.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"top\":{},\"left\":{},\"bottom\":{},\"right\":{}",
            t.first_row.saturating_sub(1),
            t.first_col.saturating_sub(1),
            t.last_row,
            t.last_col
        );
        for (key, value) in [("rowInput", &t.row_input), ("colInput", &t.col_input)] {
            if let Some(a1) = value {
                let _ = write!(out, ",\"{key}\":");
                push_str(out, a1);
            }
        }
        out.push('}');
    }
    out.push_str("]}");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Result<SheetWhatIf, EasyOfficeError> {
        let v = StrictJsonValue::parse(json)?;
        let mut styling = SheetStyling::default();
        parse_what_if(&v, &mut styling)?;
        Ok(styling.what_if)
    }

    #[test]
    fn the_wire_form_round_trips() {
        let json = r#"{"scenarios":[{"name":"높음 \"x\"","locked":true,"hidden":false,"user":"QA","comment":"c","cells":[{"ref":"B3","value":"=A1*2"}]}],"dataTables":[{"top":0,"left":0,"bottom":2,"right":1,"colInput":"A1"},{"top":4,"left":0,"bottom":6,"right":3,"rowInput":"E1","colInput":"E2"}]}"#;
        let model = parse(json).unwrap();
        assert_eq!(model.data_tables[0].first_row, 1);
        let mut out = String::new();
        write_what_if_json(&mut out, &model);
        assert_eq!(parse(&out).unwrap(), model);
        assert!(
            out.contains("\"top\":0,\"left\":0,\"bottom\":2,\"right\":1,\"colInput\":\"A1\""),
            "{out}"
        );
    }

    fn edit(
        axis: easyoffice_sheet::Axis,
        kind: easyoffice_sheet::EditKind,
        at: u32,
        count: u32,
    ) -> AxisEdit {
        AxisEdit::new(axis, kind, at, count).unwrap()
    }

    #[test]
    fn a_row_or_column_edit_moves_tables_and_scenarios_and_drops_what_it_breaks() {
        use easyoffice_sheet::{Axis, EditKind};
        let model = parse(
            r#"{"scenarios":[{"name":"a","cells":[{"ref":"B5","value":"1"}]},{"name":"b","cells":[{"ref":"B2","value":"1"}]}],
                "dataTables":[{"top":3,"left":0,"bottom":6,"right":2,"rowInput":"H1","colInput":"H2"}]}"#,
        )
        .unwrap();
        // Two rows inserted above row 3 (zero-based 2): everything below moves down by two.
        let moved = shift_what_if(&model, &edit(Axis::Row, EditKind::Insert, 2, 2));
        assert_eq!(moved.scenarios[0].cells[0].row, 6);
        assert_eq!(moved.scenarios[1].cells[0].row, 1, "above the edit stays");
        let t = &moved.data_tables[0];
        assert_eq!((t.first_row, t.last_row), (6, 8));
        assert_eq!(
            (t.row_input.as_deref(), t.col_input.as_deref()),
            (Some("H1"), Some("H2")),
            "inputs above the edit stay"
        );
        // Deleting row 5 (zero-based 4) removes scenario a (its changing cell), the table box shrinks by one row.
        let shrunk = shift_what_if(&model, &edit(Axis::Row, EditKind::Delete, 4, 1));
        assert_eq!(
            shrunk
                .scenarios
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            ["b"]
        );
        assert_eq!(
            (
                shrunk.data_tables[0].first_row,
                shrunk.data_tables[0].last_row
            ),
            (4, 5)
        );
        // Deleting the input cell's column or the table's whole header row drops the table.
        assert!(
            shift_what_if(&model, &edit(Axis::Col, EditKind::Delete, 7, 1))
                .data_tables
                .is_empty()
        );
        assert!(
            shift_what_if(&model, &edit(Axis::Row, EditKind::Delete, 3, 4))
                .data_tables
                .is_empty()
        );
        // A column insert before column B moves the box and the inputs.
        let right = shift_what_if(&model, &edit(Axis::Col, EditKind::Insert, 1, 1));
        assert_eq!(right.data_tables[0].col_input.as_deref(), Some("I2"));
        assert_eq!(right.scenarios[0].cells[0].col, 2);
    }

    #[test]
    fn deleting_the_header_row_or_column_of_a_table_drops_the_table() {
        use easyoffice_sheet::{Axis, EditKind};
        // Box rows 3..6, columns 0..2: row 3 holds the values (or the formulas) and column 0 the other header.
        let two_d = parse(r#"{"dataTables":[{"top":3,"left":0,"bottom":6,"right":2,"rowInput":"H1","colInput":"H2"}]}"#).unwrap();
        let col_only =
            parse(r#"{"dataTables":[{"top":3,"left":0,"bottom":6,"right":2,"colInput":"H2"}]}"#)
                .unwrap();
        let row_only =
            parse(r#"{"dataTables":[{"top":3,"left":0,"bottom":6,"right":2,"rowInput":"H1"}]}"#)
                .unwrap();
        for model in [&two_d, &col_only, &row_only] {
            assert!(
                shift_what_if(model, &edit(Axis::Row, EditKind::Delete, 3, 1))
                    .data_tables
                    .is_empty(),
                "the header row went"
            );
            assert!(
                shift_what_if(model, &edit(Axis::Col, EditKind::Delete, 0, 1))
                    .data_tables
                    .is_empty(),
                "the header column went"
            );
            let inner = shift_what_if(model, &edit(Axis::Row, EditKind::Delete, 4, 1));
            assert_eq!(
                (
                    inner.data_tables[0].first_row,
                    inner.data_tables[0].last_row
                ),
                (4, 5),
                "a result row going is fine"
            );
        }
        // The first value column of a table goes: the header row only shortens.
        let shorter = shift_what_if(&two_d, &edit(Axis::Col, EditKind::Delete, 1, 1));
        assert_eq!(
            (
                shorter.data_tables[0].first_col,
                shorter.data_tables[0].last_col
            ),
            (1, 1)
        );
    }

    #[test]
    fn an_insert_inside_a_table_that_pushes_it_past_a_limit_drops_it() {
        use easyoffice_sheet::{Axis, EditKind};
        let tall = |top: u32, rows: u32| {
            format!(
                "{{\"top\":{top},\"left\":0,\"bottom\":{},\"right\":1,\"colInput\":\"Z1\"}}",
                top + rows
            )
        };
        let one = parse(&format!("{{\"dataTables\":[{}]}}", tall(0, 19_000))).unwrap();
        let grown = shift_what_if(&one, &edit(Axis::Row, EditKind::Insert, 500, 2_000));
        assert!(
            grown.data_tables.is_empty(),
            "21,000 result cells pass no single table's limit"
        );
        let fits = shift_what_if(&one, &edit(Axis::Row, EditKind::Insert, 500, 900));
        assert_eq!(fits.data_tables[0].last_row, 19_900);
        // Two tables of 10,000 cells: growing the first makes the sheet's total pass 20,000, so the later table goes, in order.
        let two = parse(&format!(
            "{{\"dataTables\":[{},{}]}}",
            tall(0, 10_000),
            tall(20_000, 10_000)
        ))
        .unwrap();
        let kept = shift_what_if(&two, &edit(Axis::Row, EditKind::Insert, 5_000, 500));
        assert_eq!(kept.data_tables.len(), 1);
        assert_eq!(kept.data_tables[0].last_row, 10_500);
        assert!(
            parse_total_is_ok(&kept),
            "what is kept still parses on the next request"
        );
    }

    fn parse_total_is_ok(w: &SheetWhatIf) -> bool {
        let mut out = String::new();
        write_what_if_json(&mut out, w);
        parse(&out).is_ok()
    }

    #[test]
    fn a_block_edit_that_cuts_across_a_table_is_reported_and_one_that_covers_it_is_not() {
        use easyoffice_sheet::{Axis, EditKind};
        let model =
            parse(r#"{"dataTables":[{"top":3,"left":2,"bottom":6,"right":4,"colInput":"Z1"}]}"#)
                .unwrap();
        let cut = edit(Axis::Row, EditKind::Insert, 4, 1)
            .with_cols(3, 8)
            .unwrap();
        assert!(
            straddles_a_table(&model, &cut),
            "columns 3..8 hold only a part of columns 2..4"
        );
        let cover = edit(Axis::Row, EditKind::Insert, 4, 1)
            .with_cols(0, 8)
            .unwrap();
        assert!(!straddles_a_table(&model, &cover));
        assert!(!straddles_a_table(
            &model,
            &edit(Axis::Row, EditKind::Insert, 4, 1)
        ));
    }

    #[test]
    fn the_result_cells_of_all_tables_of_a_sheet_have_one_limit() {
        let one = |top: u32| {
            format!(
                "{{\"top\":{top},\"left\":0,\"bottom\":{},\"right\":1,\"colInput\":\"Z1\"}}",
                top + 12_000
            )
        };
        assert!(parse(&format!("{{\"dataTables\":[{}]}}", one(0))).is_ok());
        assert!(
            parse(&format!("{{\"dataTables\":[{},{}]}}", one(0), one(20_000))).is_err(),
            "two tables of 12,000 cells pass one table's limit but not the sheet's"
        );
    }

    #[test]
    fn hostile_requests_are_refused() {
        for bad_json in [
            r#"{"scenarios":[{"name":"","cells":[]}]}"#,
            r#"{"scenarios":[{"name":"a","cells":[{"ref":"??","value":"1"}]}]}"#,
            r#"{"dataTables":[{"top":0,"left":0,"bottom":1,"right":1}]}"#,
            r#"{"dataTables":[{"top":0,"left":0,"bottom":900000,"right":9000,"colInput":"A1"}]}"#,
            r#"{"dataTables":[{"top":3,"left":0,"bottom":2,"right":1,"colInput":"A1"}]}"#,
            r#"{"dataTables":[{"top":0,"left":0,"bottom":2,"right":1,"colInput":"Sheet2!A1"}]}"#,
        ] {
            assert!(parse(bad_json).is_err(), "{bad_json}");
        }
        let many = (0..=MAX_SCENARIOS)
            .map(|i| format!("{{\"name\":\"s{i}\",\"cells\":[]}}"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse(&format!("{{\"scenarios\":[{many}]}}")).is_err());
        let cells = (0..=MAX_SCENARIO_CELLS)
            .map(|i| format!("{{\"ref\":\"A{}\",\"value\":\"1\"}}", i + 1))
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse(&format!(
            "{{\"scenarios\":[{{\"name\":\"a\",\"cells\":[{cells}]}}]}}"
        ))
        .is_err());
    }
}
