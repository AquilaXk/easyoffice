//! Information and reference inspection functions (`ISREF`, `SHEET`, `SHEETS`, `CELL`, `INFO`)
//! implemented from OASIS OpenFormula 1.3 and ECMA-376 worksheet metadata rules.

use crate::array::Grid;
use crate::calc_options_runtime::in_manual_calc;
use crate::cell_info_meta::{SheetCellMeta, WorkbookMeta};
use crate::expr::FuncCallExpr;
use crate::text_format::cell_format_descriptors;
use crate::{
    CellRange, EvalContext, EvaluatedCellValue, Expr, FormulaError, PackedCellCoordinate,
    SheetEngine, WorkbookEngine,
};
use easyoffice_formats::HAlign;
use std::borrow::Cow;

type CellResult = Result<EvaluatedCellValue, FormulaError>;
type RefTarget<'a> = (Option<Cow<'a, str>>, CellRange);

#[inline]
const fn host_system_token() -> &'static str {
    if cfg!(target_os = "macos") {
        "mac"
    } else if cfg!(windows) {
        "pcdos"
    } else {
        "unix"
    }
}

/// Returns `true` when a formula AST node is `CELL(literal_info_type, static_ref)` whose
/// `info_type` reads only coordinate, format, protection, width, or workbook metadata — not the
/// referenced cell's value — so dependency graphs can omit false value cycles (PD-331).
pub(crate) fn cell_arg_is_metadata_only(f: &FuncCallExpr) -> bool {
    if !f.name.eq_ignore_ascii_case("CELL") || f.args.len() != 2 {
        return false;
    }
    let Expr::Text(info_type) = f.args[0].peeled() else {
        return false;
    };
    let is_meta_key = info_type.eq_ignore_ascii_case("address")
        || info_type.eq_ignore_ascii_case("col")
        || info_type.eq_ignore_ascii_case("color")
        || info_type.eq_ignore_ascii_case("filename")
        || info_type.eq_ignore_ascii_case("format")
        || info_type.eq_ignore_ascii_case("parentheses")
        || info_type.eq_ignore_ascii_case("protect")
        || info_type.eq_ignore_ascii_case("row")
        || info_type.eq_ignore_ascii_case("width");
    if !is_meta_key {
        return false;
    }
    matches!(
        f.args[1].peeled(),
        Expr::Cell(_) | Expr::Range(_) | Expr::SheetCell(_) | Expr::SheetRange(_)
    )
}

impl SheetEngine {
    /// Dispatches reference and workbook-information built-ins.
    pub(crate) fn eval_info_ref_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        match name {
            "ISREF" => self.fn_isref(args, ctx, depth),
            "SHEET" => self.fn_sheet(args, ctx, depth),
            "SHEETS" => self.fn_sheets(args, ctx, depth),
            "CELL" => self.fn_cell(args, ctx, depth),
            "INFO" => self.fn_info(args, ctx, depth),
            _ => Err(FormulaError::Name),
        }
    }

    fn resolve_ref_target<'a>(
        &'a self,
        expr: &'a Expr,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<Option<RefTarget<'a>>, FormulaError> {
        let ep = expr.peeled();
        if let Expr::SheetSpan(sp) = ep {
            if let Some(whole) = self.exact_quoted_sheet(sp, ctx) {
                return Ok(Some((Some(Cow::Borrowed(whole)), sp.range)));
            }
            return Err(if self.resolve_sheet_span(sp, ctx).is_err() {
                FormulaError::Ref
            } else {
                FormulaError::Value
            });
        }
        if let Expr::SpillRef(sp) = ep {
            let (sh, range) =
                self.spill_ref_range(sp.sheet.as_deref(), sp.coord, ctx, depth + 1)?;
            return Ok(Some((sh, range)));
        }
        match self.extract_range_and_sheet_ctx(ep, ctx, depth + 1)? {
            Some((sheet_opt, range, false)) if !Self::is_virtual_sheet(sheet_opt.as_deref()) => {
                Ok(Some((sheet_opt, range)))
            }
            _ => Ok(None),
        }
    }

    fn resolve_cell_meta_target<'a>(
        &'a self,
        sheet_opt: Option<&str>,
        ctx: &'a EvalContext<'_>,
    ) -> Result<(&'a SheetEngine, &'a WorkbookMeta), FormulaError> {
        let target = self
            .resolve_sheet_ref(sheet_opt, ctx)
            .ok_or(FormulaError::Ref)?;
        let wb_meta = ctx
            .workbook
            .map_or_else(|| target.workbook_meta(), WorkbookEngine::meta);
        Ok((target, wb_meta))
    }

    fn sheet_tab_number(&self, wb: &WorkbookEngine, name: Option<&str>) -> Option<usize> {
        match name {
            None => wb
                .find_sheet_index_by_id(self.resolved_sheet_id())
                .or_else(|| wb.find_sheet_index(&self.name))
                .map(|i| i + 1),
            Some(target) => wb.find_sheet_index(target).map(|i| i + 1),
        }
    }

    pub(crate) fn fn_isref(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        if args.len() != 1 {
            return Err(FormulaError::Value);
        }
        let ep = args[0].peeled();
        let is_ref = match ep {
            Expr::SheetSpan(sp) => self.resolve_sheet_span(sp, ctx).is_ok(),
            _ => matches!(self.resolve_ref_target(ep, ctx, depth), Ok(Some(_))),
        };
        Ok(EvaluatedCellValue::Boolean(is_ref))
    }

    pub(crate) fn fn_sheet(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        if args.len() > 1 {
            return Err(FormulaError::Value);
        }
        if args.is_empty() || matches!(args[0].peeled(), Expr::Missing) {
            let wb = ctx.workbook.ok_or(FormulaError::Na)?;
            let idx = self.sheet_tab_number(wb, None).ok_or(FormulaError::Na)?;
            return Ok(EvaluatedCellValue::Number(idx as f64));
        }

        if let Some((sheet_opt, _)) = self.resolve_ref_target(&args[0], ctx, depth)? {
            let wb = ctx.workbook.ok_or(FormulaError::Na)?;
            let target_name = sheet_opt.as_deref().unwrap_or(&self.name);
            let idx = self
                .sheet_tab_number(wb, Some(target_name))
                .ok_or(FormulaError::Ref)?;
            return Ok(EvaluatedCellValue::Number(idx as f64));
        }

        let val = self.eval_arg_val(&args[0], ctx, depth)?;
        let wb = ctx.workbook.ok_or(FormulaError::Na)?;
        if let EvaluatedCellValue::Text(sheet_name) = val {
            if let Some(idx) = self.sheet_tab_number(wb, Some(&sheet_name)) {
                return Ok(EvaluatedCellValue::Number(idx as f64));
            }
        }
        Err(FormulaError::Na)
    }

    pub(crate) fn fn_sheets(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        if args.len() > 1 {
            return Err(FormulaError::Value);
        }
        if args.is_empty() || matches!(args[0].peeled(), Expr::Missing) {
            let count = ctx.workbook.map_or(1, WorkbookEngine::sheet_count);
            return Ok(EvaluatedCellValue::Number(count as f64));
        }
        if let Expr::SheetSpan(sp) = args[0].peeled() {
            let sheets = self.resolve_sheet_span(sp, ctx)?;
            return Ok(EvaluatedCellValue::Number(sheets.len() as f64));
        }
        match self.resolve_ref_target(&args[0], ctx, depth)? {
            Some(_) => Ok(EvaluatedCellValue::Number(1.0)),
            None => Err(FormulaError::Value),
        }
    }

    pub(crate) fn fn_cell_grid(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<Grid, FormulaError> {
        if args.is_empty() || args.len() > 2 {
            return Err(FormulaError::Value);
        }
        let info = self.text_arg(&args[0], ctx, depth)?.to_ascii_lowercase();
        let (sheet_opt, coord) = match args.get(1) {
            None => (None, ctx.current_coord.ok_or(FormulaError::Value)?),
            Some(arg) if matches!(arg.peeled(), Expr::Missing) => {
                (None, ctx.current_coord.ok_or(FormulaError::Value)?)
            }
            Some(arg) => {
                let (s, range) = self
                    .resolve_ref_target(arg, ctx, depth)?
                    .ok_or(FormulaError::Value)?;
                let top_left = PackedCellCoordinate::new(
                    range.start.row().min(range.end.row()),
                    range.start.col().min(range.end.col()),
                )
                .map_err(|_| FormulaError::Ref)?;
                (s, top_left)
            }
        };

        if info == "contents" {
            let val = match self.eval_sheet_coord(sheet_opt.as_deref(), coord, ctx, depth) {
                EvaluatedCellValue::Empty => EvaluatedCellValue::Number(0.0),
                other => other,
            };
            return Ok(Grid::scalar(val));
        }
        if info == "type" {
            let tag = match self.eval_sheet_coord(sheet_opt.as_deref(), coord, ctx, depth) {
                EvaluatedCellValue::Empty => "b",
                EvaluatedCellValue::Text(_) => "l",
                EvaluatedCellValue::Number(_)
                | EvaluatedCellValue::Boolean(_)
                | EvaluatedCellValue::Error(_) => "v",
            };
            return Ok(Grid::scalar(EvaluatedCellValue::Text(tag.to_string())));
        }
        if info == "prefix" {
            let align = {
                let (target, _) = self.resolve_cell_meta_target(sheet_opt.as_deref(), ctx)?;
                target
                    .cell_meta()
                    .map_or(HAlign::General, |m| m.h_align(coord))
            };
            let val = self.eval_sheet_coord(sheet_opt.as_deref(), coord, ctx, depth);
            let prefix = if matches!(val, EvaluatedCellValue::Text(_)) {
                match align {
                    HAlign::Center => "^",
                    HAlign::Right => "\"",
                    HAlign::General | HAlign::Left => "'",
                }
            } else {
                ""
            };
            return Ok(Grid::scalar(EvaluatedCellValue::Text(prefix.to_string())));
        }

        let (target, wb_meta) = self.resolve_cell_meta_target(sheet_opt.as_deref(), ctx)?;

        if info == "width" {
            let (width, is_default) = target.cell_meta().map_or_else(
                || SheetCellMeta::default().col_width_info(coord.col()),
                |m| m.col_width_info(coord.col()),
            );
            return Ok(Grid::from_rows(
                1,
                2,
                vec![
                    EvaluatedCellValue::Number(f64::from(width)),
                    EvaluatedCellValue::Boolean(is_default),
                ],
            ));
        }

        let scalar = match info.as_str() {
            "address" => {
                let same_sheet = sheet_opt.is_none()
                    || WorkbookEngine::is_same_sheet_identity(&target.name, &self.name);
                let formatted = if same_sheet {
                    format!(
                        "${}${}",
                        PackedCellCoordinate::format_col_label(coord.col()),
                        coord.row() + 1
                    )
                } else {
                    wb_meta.qualified_address(&target.name, coord)
                };
                EvaluatedCellValue::Text(formatted)
            }
            "row" => EvaluatedCellValue::Number(f64::from(coord.row() + 1)),
            "col" => EvaluatedCellValue::Number(f64::from(coord.col() + 1)),
            "filename" => EvaluatedCellValue::Text(wb_meta.filename_for_sheet(&target.name)),
            "format" | "color" | "parentheses" => {
                let code = target
                    .cell_meta()
                    .and_then(|m| m.resolve_format_code(coord));
                let (fmt, color, parens) = cell_format_descriptors(code);
                match info.as_str() {
                    "format" => EvaluatedCellValue::Text(fmt),
                    "color" => EvaluatedCellValue::Number(if color { 1.0 } else { 0.0 }),
                    _ => EvaluatedCellValue::Number(if parens { 1.0 } else { 0.0 }),
                }
            }
            "protect" => {
                let locked = target.cell_meta().is_none_or(|m| m.is_locked(coord));
                EvaluatedCellValue::Number(if locked { 1.0 } else { 0.0 })
            }
            _ => return Err(FormulaError::Value),
        };
        Ok(Grid::scalar(scalar))
    }

    pub(crate) fn fn_cell(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        let grid = self.fn_cell_grid(args, ctx, depth)?;
        match grid.top_left() {
            EvaluatedCellValue::Error(e) => Err(e),
            other => Ok(other),
        }
    }

    pub(crate) fn fn_info(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        if args.len() != 1 {
            return Err(FormulaError::Value);
        }
        let info_type = self.text_arg(&args[0], ctx, depth)?.to_ascii_lowercase();
        let wb_meta = ctx
            .workbook
            .map_or_else(|| self.workbook_meta(), WorkbookEngine::meta);

        match info_type.as_str() {
            "directory" => Ok(EvaluatedCellValue::Text(wb_meta.directory_with_sep())),
            "numfile" => {
                let count = ctx.workbook.map_or(1, WorkbookEngine::sheet_count);
                Ok(EvaluatedCellValue::Number(count as f64))
            }
            "origin" => {
                let text = self
                    .cell_meta()
                    .map_or_else(|| "$A:$A$1".to_string(), SheetCellMeta::origin_text);
                Ok(EvaluatedCellValue::Text(text))
            }
            "osversion" => Ok(EvaluatedCellValue::Text(
                wb_meta.effective_osversion().to_string(),
            )),
            "recalc" => Ok(EvaluatedCellValue::Text(
                if in_manual_calc() {
                    "Manual"
                } else {
                    "Automatic"
                }
                .to_string(),
            )),
            "release" => Ok(EvaluatedCellValue::Text(
                wb_meta.effective_release().to_string(),
            )),
            "system" => Ok(EvaluatedCellValue::Text(host_system_token().to_string())),
            "memavail" | "memused" | "totmem" | "timezone" => Err(FormulaError::Na),
            _ => Err(FormulaError::Value),
        }
    }
}
