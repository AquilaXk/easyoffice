//! OpenFormula 1.3 §6.9 relational database functions: `DAVERAGE`, `DCOUNT`, `DCOUNTA`, `DGET`,
//! `DMAX`, `DMIN`, `DPRODUCT`, `DSTDEV`, `DSTDEVP`, `DSUM`, `DVAR`, and `DVARP`.
//!
//! Compiles the criteria table once via [`CompiledCriteria`], resolves only referenced columns
//! during record streaming, and maintains online Welford variance/mean in a single pass.

use crate::criteria::CompiledCriteria;
use crate::range_refs::StreamingRangeSpec;
use crate::{
    EvalContext, EvaluatedCellValue, Expr, FormulaError, PackedCellCoordinate, SheetEngine,
};

type CellResult = Result<EvaluatedCellValue, FormulaError>;

/// Maximum cells accepted in a criteria block (`#VALUE!` fail-closed above).
const MAX_CRITERIA_CELLS: usize = 4_096;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DbOp {
    Average,
    Count,
    CountA,
    Get,
    Max,
    Min,
    Product,
    Stdev,
    StdevP,
    Sum,
    Var,
    VarP,
}

impl DbOp {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "DAVERAGE" => Self::Average,
            "DCOUNT" => Self::Count,
            "DCOUNTA" => Self::CountA,
            "DGET" => Self::Get,
            "DMAX" => Self::Max,
            "DMIN" => Self::Min,
            "DPRODUCT" => Self::Product,
            "DSTDEV" => Self::Stdev,
            "DSTDEVP" => Self::StdevP,
            "DSUM" => Self::Sum,
            "DVAR" => Self::Var,
            "DVARP" => Self::VarP,
            _ => return None,
        })
    }
}

/// Rectangular grid backed by either a live worksheet range or an evaluated array value.
enum TableGrid<'a> {
    Range(StreamingRangeSpec<'a>),
    Memory {
        rows: usize,
        cols: usize,
        cells: Vec<EvaluatedCellValue>,
    },
}

impl<'a> TableGrid<'a> {
    fn from_expr(
        engine: &SheetEngine,
        expr: &'a Expr,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<Self, FormulaError> {
        if let Some(spec) = engine.extract_streaming_range_ctx(expr, ctx, depth)? {
            return Ok(Self::Range(spec));
        }
        let grid = engine
            .eval_val(expr, &crate::array::Env::default(), ctx, depth)?
            .into_grid()?;
        Ok(Self::Memory {
            rows: grid.rows,
            cols: grid.cols,
            cells: grid.data.clone(),
        })
    }

    fn dims(&self) -> (usize, usize) {
        match self {
            Self::Range(spec) => (spec.3, spec.4),
            Self::Memory { rows, cols, .. } => (*rows, *cols),
        }
    }

    fn cell(
        &self,
        engine: &SheetEngine,
        r: usize,
        c: usize,
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        match self {
            Self::Range(spec) => engine.eval_streaming_cell_allow_error(spec, r, c, ctx, depth),
            Self::Memory { cols, cells, .. } => Ok(cells[r * cols + c].clone()),
        }
    }
}

/// Single-pass online database aggregator using Welford variance accumulation.
struct DbStats {
    op: DbOp,
    num_count: usize,
    non_empty_count: usize,
    mean: f64,
    m2: f64,
    sum: f64,
    product: f64,
    min: f64,
    max: f64,
    first_get: Option<EvaluatedCellValue>,
}

impl DbStats {
    fn new(op: DbOp) -> Self {
        Self {
            op,
            num_count: 0,
            non_empty_count: 0,
            mean: 0.0,
            m2: 0.0,
            sum: 0.0,
            product: 1.0,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
            first_get: None,
        }
    }

    fn push(&mut self, cell: EvaluatedCellValue) -> Result<(), FormulaError> {
        if let EvaluatedCellValue::Error(e) = cell {
            return Err(e);
        }
        if matches!(cell, EvaluatedCellValue::Empty) {
            return Ok(());
        }
        self.non_empty_count += 1;
        if self.op == DbOp::Get {
            if self.first_get.is_some() {
                return Err(FormulaError::Num);
            }
            self.first_get = Some(cell);
            return Ok(());
        }
        if self.op == DbOp::CountA {
            return Ok(());
        }
        if let EvaluatedCellValue::Number(v) = cell {
            if !v.is_finite() {
                return Err(FormulaError::Num);
            }
            self.num_count += 1;
            self.sum += v;
            self.product *= v;
            self.min = self.min.min(v);
            self.max = self.max.max(v);
            let delta = v - self.mean;
            self.mean += delta / (self.num_count as f64);
            let delta2 = v - self.mean;
            self.m2 += delta * delta2;
        }
        Ok(())
    }

    fn finish(self) -> CellResult {
        let val = match self.op {
            DbOp::Count => EvaluatedCellValue::Number(self.num_count as f64),
            DbOp::CountA => EvaluatedCellValue::Number(self.non_empty_count as f64),
            DbOp::Get => return self.first_get.ok_or(FormulaError::Value),
            DbOp::Sum => EvaluatedCellValue::Number(self.sum),
            DbOp::Product => EvaluatedCellValue::Number(if self.num_count == 0 {
                0.0
            } else {
                self.product
            }),
            DbOp::Average => {
                if self.num_count == 0 {
                    return Err(FormulaError::DivByZero);
                }
                EvaluatedCellValue::Number(self.mean)
            }
            DbOp::Min => {
                EvaluatedCellValue::Number(if self.num_count == 0 { 0.0 } else { self.min })
            }
            DbOp::Max => {
                EvaluatedCellValue::Number(if self.num_count == 0 { 0.0 } else { self.max })
            }
            DbOp::Var => {
                if self.num_count < 2 {
                    return Err(FormulaError::DivByZero);
                }
                EvaluatedCellValue::Number(self.m2 / ((self.num_count - 1) as f64))
            }
            DbOp::VarP => {
                if self.num_count == 0 {
                    return Err(FormulaError::DivByZero);
                }
                EvaluatedCellValue::Number(self.m2 / (self.num_count as f64))
            }
            DbOp::Stdev => {
                if self.num_count < 2 {
                    return Err(FormulaError::DivByZero);
                }
                EvaluatedCellValue::Number((self.m2 / ((self.num_count - 1) as f64)).sqrt())
            }
            DbOp::StdevP => {
                if self.num_count == 0 {
                    return Err(FormulaError::DivByZero);
                }
                EvaluatedCellValue::Number((self.m2 / (self.num_count as f64)).sqrt())
            }
        };
        Ok(val)
    }
}

/// One compiled predicate term: `(optional matching column in DB, compiled matcher)`.
struct CriterionTerm {
    db_col: Option<usize>,
    matcher: CompiledCriteria,
    raw_text_or_zero: bool,
}

fn header_key(v: &EvaluatedCellValue) -> Result<String, FormulaError> {
    match v {
        EvaluatedCellValue::Error(e) => Err(*e),
        other => Ok(other.to_display_string().trim().to_ascii_lowercase()),
    }
}

fn find_field_column(
    headers: &[String],
    field_val: &EvaluatedCellValue,
) -> Result<usize, FormulaError> {
    match field_val {
        EvaluatedCellValue::Error(e) => Err(*e),
        EvaluatedCellValue::Number(n) => {
            let idx = n.trunc() as isize;
            if idx < 1 || (idx as usize) > headers.len() {
                Err(FormulaError::Value)
            } else {
                Ok((idx as usize) - 1)
            }
        }
        EvaluatedCellValue::Text(name) => {
            let needle = name.trim().to_ascii_lowercase();
            headers
                .iter()
                .position(|h| *h == needle)
                .ok_or(FormulaError::Value)
        }
        _ => Err(FormulaError::Value),
    }
}

impl SheetEngine {
    pub(crate) fn eval_db_func(
        &self,
        name: &str,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        let op = DbOp::from_name(name).ok_or(FormulaError::Name)?;
        if args.len() != 3 {
            return Err(FormulaError::Value);
        }
        let db = TableGrid::from_expr(self, &args[0], ctx, depth)?;
        let (db_rows, db_cols) = db.dims();
        if db_rows < 2 || db_cols == 0 {
            return Err(FormulaError::Value);
        }

        let mut headers = Vec::with_capacity(db_cols);
        for c in 0..db_cols {
            let h = db.cell(self, 0, c, ctx, depth)?;
            headers.push(header_key(&h)?);
        }

        let field_col = if matches!(args[1].peeled(), Expr::Missing)
            && matches!(op, DbOp::Count | DbOp::CountA)
        {
            None
        } else {
            let field_val = self.eval_arg_val(&args[1], ctx, depth)?;
            Some(find_field_column(&headers, &field_val)?)
        };

        let crit = TableGrid::from_expr(self, &args[2], ctx, depth)?;
        let (crit_rows, crit_cols) = crit.dims();
        if crit_rows < 2
            || crit_cols == 0
            || crit_rows.saturating_mul(crit_cols) > MAX_CRITERIA_CELLS
        {
            return Err(FormulaError::Value);
        }

        let mut crit_col_map = Vec::with_capacity(crit_cols);
        for c in 0..crit_cols {
            let ch = header_key(&crit.cell(self, 0, c, ctx, depth)?)?;
            let mapped = if ch.is_empty() {
                None
            } else {
                headers.iter().position(|h| *h == ch)
            };
            crit_col_map.push(mapped);
        }

        let mut clauses: Vec<Vec<CriterionTerm>> = Vec::with_capacity(crit_rows - 1);
        for r in 1..crit_rows {
            let mut and_terms = Vec::new();
            for (c, &db_col) in crit_col_map.iter().enumerate() {
                let raw = crit.cell(self, r, c, ctx, depth)?;
                if matches!(raw, EvaluatedCellValue::Empty) {
                    continue;
                }
                if let EvaluatedCellValue::Error(e) = raw {
                    return Err(e);
                }
                let raw_text_or_zero = match &raw {
                    EvaluatedCellValue::Text(_) => true,
                    EvaluatedCellValue::Number(n) => *n == 0.0,
                    _ => false,
                };
                and_terms.push(CriterionTerm {
                    db_col,
                    matcher: CompiledCriteria::compile(&raw),
                    raw_text_or_zero,
                });
            }
            clauses.push(and_terms);
        }

        let mut acc = DbStats::new(op);
        for r in 1..db_rows {
            if (r & 1023) == 0 {
                ctx.charge_steps(1)?;
                ctx.poll_deadline();
                if ctx.expired() {
                    return Err(FormulaError::Value);
                }
            }
            let matches_any = clauses.iter().any(|terms| {
                terms.iter().all(|term| match term.db_col {
                    Some(col) => db
                        .cell(self, r, col, ctx, depth)
                        .is_ok_and(|cell| term.matcher.matches(&cell)),
                    // Unmatched header column: calculated boolean TRUE passes, text/zero criteria fail.
                    None => !term.raw_text_or_zero,
                })
            });
            if !matches_any {
                continue;
            }
            match field_col {
                Some(col) => {
                    let v = db.cell(self, r, col, ctx, depth)?;
                    acc.push(v)?;
                }
                None => {
                    // Row-count mode when field argument is omitted on DCOUNT/DCOUNTA.
                    acc.non_empty_count += 1;
                    acc.num_count += 1;
                }
            }
        }
        acc.finish()
    }

    #[allow(dead_code)]
    fn _ensure_coord_link(_p: PackedCellCoordinate) {}
}
