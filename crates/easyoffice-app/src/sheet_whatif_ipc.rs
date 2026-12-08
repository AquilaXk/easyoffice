//! `evaluate_sheet` with `sessionAction` `whatIf` (PD-464): 가상 분석·해 찾기·빠른 채우기. 명령 수는 그대로다.
//!
//! `op`마다 요청과 답이 다르다. 셀 위치는 0부터 세는 `row`·`col`이 아니라 A1 글자다.
//! - `dataTable` `{session, sheet, top, left, bottom, right, rowInput?, colInput?}` -> `{top, left, rows, cols, values:[text], evaluations}`
//!   (범위는 머리글을 포함한 0부터 세는 닫힌 구간, 값은 행 우선).
//! - `scenarioSummary` `{session, sheet, scenarios:[{name, changes:[{cell, value}]}], results:[ref]}` -> `{current:[text], scenarios:[[text]]}`.
//! - `solve` `{session, sheet, job, objective, goal:"max"|"min"|{value}, variables:[ref], constraints:[{lhs, rel, rhs?}], method:"lp"|"grg",
//!   nonNegative}` -> `{status, values:[n], cells:[A1], objective, points}`. 계산 동안 세션 자물쇠를 잡지 않고, `job` 이름으로 취소를 받는다.
//! - `cancel` `{job}`: 같은 `job`의 해 찾기를 멈춘다.
//! - `flashFill` `{examples:[{inputs:[text], output}], rows:[[text]]}` -> `{values:[text|null]}` (세션 없이).
//!
//! 참조는 `시트!A1:B3` 꼴이고 시트가 없으면 `sheet`다. 범위는 펼치기 전에 칸 수를 센다.

use crate::sheet_session::{registry, session_id, EXPIRED};
use crate::EasyOfficeIpcRouter;
use easyoffice_formats::{EasyOfficeError, StrictJsonValue};
use easyoffice_sheet::whatif::analysis::{
    self, AnalysisCell, AnalysisRequest, AnalysisTool, SheetRect,
};
use easyoffice_sheet::whatif::data_table::{self, DataTableSpec};
use easyoffice_sheet::whatif::flash_fill::{self, Example};
use easyoffice_sheet::whatif::scenario::{self, ScenarioInput};
use easyoffice_sheet::whatif::solver::{
    self, Constraint, Goal, Method, Relation, Rhs, SolveStatus, SolverOptions, SolverProblem,
    SolverReport,
};
use easyoffice_sheet::whatif::{CellAddr, WhatIfError};
use easyoffice_sheet::{EvaluatedCellValue, PackedCellCoordinate, WorkbookEngine};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

type Entries = [(String, StrictJsonValue)];

/// 동시에 도는 해 찾기 작업 수.
const MAX_JOBS: usize = 4;
const MAX_JOB_NAME_BYTES: usize = 64;
/// The answer of a data table or a scenario summary that a `cancel` stopped.
const CANCELLED: &str = "{\"cancelled\":true}";
const MAX_REF_BYTES: usize = 256;

fn bad(what: &str) -> EasyOfficeError {
    EasyOfficeError::InvalidArgument(format!("가상 분석 요청이 올바르지 않습니다: {what}"))
}

fn from_engine(err: WhatIfError) -> EasyOfficeError {
    match err {
        WhatIfError::Limit(msg) => EasyOfficeError::ResourceBudgetExceeded(msg),
        WhatIfError::Invalid(msg) => EasyOfficeError::InvalidArgument(msg),
        WhatIfError::Cancelled => EasyOfficeError::InvalidArgument(err.to_string()),
    }
}

fn jobs() -> &'static Mutex<HashMap<String, Arc<AtomicBool>>> {
    static JOBS: std::sync::OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> =
        std::sync::OnceLock::new();
    JOBS.get_or_init(Mutex::default)
}

/// 작업 이름을 등록하고, 끝나면 지우는 표지.
struct JobGuard(String);

impl JobGuard {
    fn start(name: &str) -> Result<(Self, Arc<AtomicBool>), EasyOfficeError> {
        if name.is_empty() || name.len() > MAX_JOB_NAME_BYTES {
            return Err(bad("job"));
        }
        let mut map = jobs().lock().unwrap_or_else(PoisonError::into_inner);
        if map.len() >= MAX_JOBS || map.contains_key(name) {
            return Err(EasyOfficeError::ResourceBudgetExceeded(
                "해 찾기가 이미 실행 중입니다.".to_string(),
            ));
        }
        let flag = Arc::new(AtomicBool::new(false));
        map.insert(name.to_string(), Arc::clone(&flag));
        Ok((Self(name.to_string()), flag))
    }
}

impl Drop for JobGuard {
    fn drop(&mut self) {
        jobs()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.0);
    }
}

fn str_field<'a>(entries: &'a Entries, key: &str) -> Result<&'a str, EasyOfficeError> {
    StrictJsonValue::get_field(entries, key)
        .and_then(StrictJsonValue::as_str)
        .ok_or_else(|| bad(key))
}

fn num(value: &StrictJsonValue, what: &str) -> Result<f64, EasyOfficeError> {
    match value {
        StrictJsonValue::Number(text) => text
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or_else(|| bad(what)),
        _ => Err(bad(what)),
    }
}

fn u32_field(entries: &Entries, key: &str) -> Result<u32, EasyOfficeError> {
    let n = num(
        StrictJsonValue::get_field(entries, key).ok_or_else(|| bad(key))?,
        key,
    )?;
    if n < 0.0 || n.fract() != 0.0 || n >= f64::from(PackedCellCoordinate::MAX_ROWS) {
        return Err(bad(key));
    }
    Ok(n as u32)
}

/// `시트!A1:B3`을 시트 이름과 0부터 세는 닫힌 구간으로 읽는다.
fn parse_ref(text: &str, default_sheet: &str) -> Result<(String, [u32; 4]), EasyOfficeError> {
    if text.len() > MAX_REF_BYTES {
        return Err(bad("참조가 너무 깁니다"));
    }
    let (sheet, area) = match text.rfind('!') {
        Some(at) => {
            let name = text[..at].trim();
            let name = name
                .strip_prefix('\'')
                .and_then(|n| n.strip_suffix('\''))
                .map_or_else(|| name.to_string(), |n| n.replace("''", "'"));
            (name, &text[at + 1..])
        }
        None => (default_sheet.to_string(), text),
    };
    let area = area.replace('$', "");
    let (first, last) = area.split_once(':').unwrap_or((&area, &area));
    let a = PackedCellCoordinate::parse_a1(first.trim()).map_err(|_| bad("참조"))?;
    let b = PackedCellCoordinate::parse_a1(last.trim()).map_err(|_| bad("참조"))?;
    let rect = [
        a.row().min(b.row()),
        a.col().min(b.col()),
        a.row().max(b.row()),
        a.col().max(b.col()),
    ];
    Ok((sheet, rect))
}

/// 참조가 가리키는 셀들(행 우선). 칸 수가 `max`를 넘으면 펼치지 않고 거부한다.
fn cells_of(text: &str, default_sheet: &str, max: usize) -> Result<Vec<CellAddr>, EasyOfficeError> {
    let (sheet, [r1, c1, r2, c2]) = parse_ref(text, default_sheet)?;
    let count = (u64::from(r2 - r1) + 1) * (u64::from(c2 - c1) + 1);
    if count > max as u64 {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "참조의 셀이 {max}개를 넘습니다."
        )));
    }
    let mut out = Vec::with_capacity(count as usize);
    for r in r1..=r2 {
        for c in c1..=c2 {
            out.push(CellAddr::new(sheet.clone(), r, c).map_err(from_engine)?);
        }
    }
    Ok(out)
}

fn one_cell(text: &str, default_sheet: &str) -> Result<CellAddr, EasyOfficeError> {
    let mut cells = cells_of(text, default_sheet, 1)?;
    cells.pop().ok_or_else(|| bad("참조"))
}

fn push_text(out: &mut String, text: &str) {
    out.push('"');
    EasyOfficeIpcRouter::escape_json_into(out, text);
    out.push('"');
}

fn push_values(out: &mut String, values: &[EvaluatedCellValue]) {
    out.push('[');
    for (i, v) in values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_text(out, &v.to_display_string());
    }
    out.push(']');
}

/// 세션의 통합 문서 복사본. 세션이 없으면 `None`.
fn session_workbook(
    entries: &Entries,
    owner: &str,
) -> Result<Option<WorkbookEngine>, EasyOfficeError> {
    let id = session_id(entries)?;
    let Some(handle) = registry().checkout(id, owner, Instant::now()) else {
        return Ok(None);
    };
    let Ok(session) = handle.lock() else {
        registry().forget(id);
        return Ok(None);
    };
    Ok(Some(session.workbook().clone()))
}

impl EasyOfficeIpcRouter {
    pub(crate) fn sheet_session_what_if(
        entries: &Entries,
        owner: &str,
    ) -> Result<String, EasyOfficeError> {
        match str_field(entries, "op")? {
            "cancel" => cancel(entries),
            "flashFill" => flash_fill_op(entries),
            op => {
                let Some(wb) = session_workbook(entries, owner)? else {
                    return Ok(EXPIRED.to_string());
                };
                match op {
                    "dataTable" => data_table_op(&wb, entries),
                    "scenarioSummary" => scenario_op(&wb, entries),
                    "solve" => solve_op(&wb, entries),
                    "dataAnalysis" => data_analysis_op(&wb, entries),
                    _ => Err(bad("op")),
                }
            }
        }
    }
}

fn cancel(entries: &Entries) -> Result<String, EasyOfficeError> {
    let name = str_field(entries, "job")?;
    let found = jobs()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(name)
        .map(|flag| flag.store(true, Ordering::Relaxed))
        .is_some();
    Ok(format!("{{\"cancelled\":{found}}}"))
}

fn data_table_op(wb: &WorkbookEngine, entries: &Entries) -> Result<String, EasyOfficeError> {
    let sheet = str_field(entries, "sheet")?;
    let input = |key: &str| -> Result<Option<CellAddr>, EasyOfficeError> {
        EasyOfficeIpcRouter::optional_json_str(entries, key)?
            .filter(|t| !t.trim().is_empty())
            .map(|t| one_cell(t, sheet))
            .transpose()
    };
    let spec = DataTableSpec {
        sheet: sheet.to_string(),
        top: u32_field(entries, "top")?,
        left: u32_field(entries, "left")?,
        bottom: u32_field(entries, "bottom")?,
        right: u32_field(entries, "right")?,
        row_input: input("rowInput")?,
        col_input: input("colInput")?,
    };
    let (_guard, cancel) = JobGuard::start(str_field(entries, "job")?)?;
    let result = match data_table::compute(wb, &spec, &cancel) {
        Err(WhatIfError::Cancelled) => return Ok(CANCELLED.to_string()),
        other => other.map_err(from_engine)?,
    };
    let mut out = format!(
        "{{\"top\":{},\"left\":{},\"rows\":{},\"cols\":{},\"evaluations\":{},\"values\":",
        result.top, result.left, result.rows, result.cols, result.evaluations
    );
    push_values(&mut out, &result.values);
    out.push('}');
    Ok(out)
}

fn scenario_op(wb: &WorkbookEngine, entries: &Entries) -> Result<String, EasyOfficeError> {
    let sheet = str_field(entries, "sheet")?;
    let list = |key: &str| {
        StrictJsonValue::get_field(entries, key)
            .and_then(StrictJsonValue::as_array)
            .ok_or_else(|| bad(key))
    };
    let results = list("results")?
        .iter()
        .map(|v| one_cell(v.as_str().ok_or_else(|| bad("results"))?, sheet))
        .collect::<Result<Vec<_>, _>>()?;
    let mut scenarios = Vec::new();
    for item in list("scenarios")? {
        let obj = item.as_object().ok_or_else(|| bad("scenarios"))?;
        let mut changes = Vec::new();
        for change in StrictJsonValue::get_field(obj, "changes")
            .and_then(StrictJsonValue::as_array)
            .ok_or_else(|| bad("changes"))?
        {
            let c = change.as_object().ok_or_else(|| bad("changes"))?;
            changes.push((
                one_cell(str_field(c, "cell")?, sheet)?,
                str_field(c, "value")?.to_string(),
            ));
        }
        scenarios.push(ScenarioInput {
            name: StrictJsonValue::get_str(obj, "name")
                .unwrap_or("")
                .to_string(),
            changes,
        });
    }
    let (_guard, cancel) = JobGuard::start(str_field(entries, "job")?)?;
    let values = match scenario::summarize(wb, &scenarios, &results, &cancel) {
        Err(WhatIfError::Cancelled) => return Ok(CANCELLED.to_string()),
        other => other.map_err(from_engine)?,
    };
    let mut out = String::from("{\"current\":");
    push_values(&mut out, &values.current);
    out.push_str(",\"scenarios\":[");
    for (i, row) in values.per_scenario.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_values(&mut out, row);
    }
    out.push_str("]}");
    Ok(out)
}

fn parse_goal(entries: &Entries) -> Result<Goal, EasyOfficeError> {
    match StrictJsonValue::get_field(entries, "goal") {
        Some(StrictJsonValue::Str(s)) if s == "max" => Ok(Goal::Max),
        Some(StrictJsonValue::Str(s)) if s == "min" => Ok(Goal::Min),
        Some(StrictJsonValue::Object(obj)) => Ok(Goal::Value(num(
            StrictJsonValue::get_field(obj, "value").ok_or_else(|| bad("goal"))?,
            "goal",
        )?)),
        _ => Err(bad("goal")),
    }
}

fn parse_constraint(item: &StrictJsonValue, sheet: &str) -> Result<Constraint, EasyOfficeError> {
    let obj = item.as_object().ok_or_else(|| bad("constraints"))?;
    let lhs = cells_of(str_field(obj, "lhs")?, sheet, solver::MAX_ROWS)?;
    let relation = match str_field(obj, "rel")? {
        "<=" => Relation::Le,
        ">=" => Relation::Ge,
        "=" => Relation::Eq,
        "int" => Relation::Int,
        "bin" => Relation::Bin,
        _ => return Err(bad("rel")),
    };
    let rhs = match StrictJsonValue::get_field(obj, "rhs") {
        None | Some(StrictJsonValue::Null) => Rhs::None,
        Some(StrictJsonValue::Str(text)) => Rhs::Cells(cells_of(text, sheet, solver::MAX_ROWS)?),
        Some(n) => Rhs::Number(num(n, "rhs")?),
    };
    Ok(Constraint { lhs, relation, rhs })
}

fn status_code(status: SolveStatus) -> &'static str {
    match status {
        SolveStatus::Optimal => "optimal",
        SolveStatus::Converged => "converged",
        SolveStatus::Infeasible => "infeasible",
        SolveStatus::Unbounded => "unbounded",
        SolveStatus::NotLinear => "notLinear",
        SolveStatus::LimitReached => "limit",
        SolveStatus::Cancelled => "cancelled",
    }
}

fn parse_solver_options(entries: &Entries) -> Result<SolverOptions, EasyOfficeError> {
    let mut opts = SolverOptions::default();
    let Some(raw) = StrictJsonValue::get_field(entries, "options") else {
        return Ok(opts);
    };
    if matches!(raw, StrictJsonValue::Null) {
        return Ok(opts);
    }
    let obj = raw.as_object().ok_or_else(|| bad("options"))?;
    if let Some(v) = StrictJsonValue::get_field(obj, "precision") {
        opts.precision = num(v, "options.precision")?;
    }
    if let Some(v) = StrictJsonValue::get_field(obj, "convergence") {
        opts.convergence = num(v, "options.convergence")?;
    }
    if let Some(v) = StrictJsonValue::get_field(obj, "maxIterations") {
        let n = num(v, "options.maxIterations")?;
        if n < 1.0 || n.fract() != 0.0 || n > f64::from(solver::MAX_ITERATIONS) {
            return Err(bad("options.maxIterations"));
        }
        opts.max_iterations = n as u32;
    }
    if let Some(v) = StrictJsonValue::get_field(obj, "integerTolerance") {
        opts.integer_tolerance = num(v, "options.integerTolerance")?;
    }
    if let Some(v) = StrictJsonValue::get_field(obj, "autoScaling") {
        opts.auto_scaling = v.as_bool().ok_or_else(|| bad("options.autoScaling"))?;
    }
    opts.validate().map_err(from_engine)?;
    Ok(opts)
}

fn push_opt_num(out: &mut String, v: Option<f64>) {
    match v.filter(|x| x.is_finite()) {
        Some(n) => out.push_str(&n.to_string()),
        None => out.push_str("null"),
    }
}

fn rel_str(rel: Relation) -> &'static str {
    match rel {
        Relation::Le => "<=",
        Relation::Ge => ">=",
        Relation::Eq => "=",
        Relation::Int => "int",
        Relation::Bin => "bin",
    }
}

fn push_solver_report(out: &mut String, rep: &SolverReport) {
    out.push_str("{\"objectiveCell\":");
    push_text(out, &rep.objective_cell);
    out.push_str(",\"initialObjective\":");
    push_opt_num(out, Some(rep.initial_objective));
    out.push_str(",\"finalObjective\":");
    push_opt_num(out, Some(rep.final_objective));
    out.push_str(",\"variables\":[");
    for (i, v) in rep.variables.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"cell\":");
        push_text(out, &v.cell);
        out.push_str(",\"initial\":");
        push_opt_num(out, Some(v.initial));
        out.push_str(",\"final\":");
        push_opt_num(out, Some(v.final_val));
        out.push_str(&format!(",\"integer\":{},\"objCoef\":", v.integer));
        push_opt_num(out, v.obj_coef);
        out.push_str(",\"reducedCost\":");
        push_opt_num(out, v.reduced_cost);
        out.push_str(",\"lowerLimit\":");
        push_opt_num(out, v.lower_limit);
        out.push_str(",\"lowerObj\":");
        push_opt_num(out, v.lower_obj);
        out.push_str(",\"upperLimit\":");
        push_opt_num(out, v.upper_limit);
        out.push_str(",\"upperObj\":");
        push_opt_num(out, v.upper_obj);
        out.push('}');
    }
    out.push_str("],\"constraints\":[");
    for (i, c) in rep.constraints.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"cell\":");
        push_text(out, &c.cell);
        out.push_str(",\"value\":");
        push_opt_num(out, Some(c.cell_value));
        out.push_str(",\"rel\":");
        push_text(out, rel_str(c.relation));
        out.push_str(",\"rhs\":");
        push_opt_num(out, Some(c.rhs_value));
        out.push_str(&format!(",\"binding\":{},\"slack\":", c.binding));
        push_opt_num(out, Some(c.slack));
        out.push_str(",\"shadowPrice\":");
        push_opt_num(out, c.shadow_price);
        out.push('}');
    }
    out.push_str("]}");
}

fn solve_op(wb: &WorkbookEngine, entries: &Entries) -> Result<String, EasyOfficeError> {
    let sheet = str_field(entries, "sheet")?;
    let mut variables = Vec::new();
    for item in StrictJsonValue::get_field(entries, "variables")
        .and_then(StrictJsonValue::as_array)
        .ok_or_else(|| bad("variables"))?
    {
        let room = solver::MAX_VARIABLES + 1 - variables.len().min(solver::MAX_VARIABLES);
        variables.extend(cells_of(
            item.as_str().ok_or_else(|| bad("variables"))?,
            sheet,
            room,
        )?);
    }
    let constraints = StrictJsonValue::get_field(entries, "constraints")
        .and_then(StrictJsonValue::as_array)
        .ok_or_else(|| bad("constraints"))?
        .iter()
        .map(|item| parse_constraint(item, sheet))
        .collect::<Result<Vec<_>, _>>()?;
    let options = parse_solver_options(entries)?;
    let include_report = StrictJsonValue::get_field(entries, "includeReport")
        .and_then(StrictJsonValue::as_bool)
        .unwrap_or(false);
    let problem = SolverProblem {
        objective: one_cell(str_field(entries, "objective")?, sheet)?,
        goal: parse_goal(entries)?,
        variables,
        constraints,
        method: match str_field(entries, "method")? {
            "lp" => Method::SimplexLp,
            "grg" => Method::Grg,
            _ => return Err(bad("method")),
        },
        assume_non_negative: StrictJsonValue::get_field(entries, "nonNegative")
            .and_then(StrictJsonValue::as_bool)
            .unwrap_or(false),
        options,
        include_report,
    };
    let (_guard, cancel) = JobGuard::start(str_field(entries, "job")?)?;
    let outcome = solver::solve(wb, &problem, &cancel).map_err(from_engine)?;
    Ok(format_solve_outcome(&problem, &outcome))
}

fn format_solve_outcome(problem: &SolverProblem, outcome: &solver::SolveOutcome) -> String {
    let mut out = format!(
        "{{\"status\":\"{}\",\"points\":{},\"objective\":",
        status_code(outcome.status),
        outcome.points
    );
    push_opt_num(&mut out, outcome.objective);
    out.push_str(",\"cells\":[");
    for (i, cell) in problem.variables.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_text(&mut out, &cell.at.to_a1());
    }
    out.push_str("],\"values\":[");
    for (i, &v) in outcome.values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_opt_num(&mut out, Some(v));
    }
    out.push(']');
    if let Some(ref rep) = outcome.report {
        out.push_str(",\"report\":");
        push_solver_report(&mut out, rep);
    }
    out.push('}');
    out
}

fn flash_fill_op(entries: &Entries) -> Result<String, EasyOfficeError> {
    let texts = |value: &StrictJsonValue| -> Result<Vec<String>, EasyOfficeError> {
        value
            .as_array()
            .ok_or_else(|| bad("inputs"))?
            .iter()
            .map(|t| t.as_str().map(str::to_string).ok_or_else(|| bad("inputs")))
            .collect()
    };
    let mut examples = Vec::new();
    for item in StrictJsonValue::get_field(entries, "examples")
        .and_then(StrictJsonValue::as_array)
        .ok_or_else(|| bad("examples"))?
    {
        let obj = item.as_object().ok_or_else(|| bad("examples"))?;
        examples.push(Example {
            inputs: texts(StrictJsonValue::get_field(obj, "inputs").ok_or_else(|| bad("inputs"))?)?,
            output: str_field(obj, "output")?.to_string(),
        });
    }
    let rows = StrictJsonValue::get_field(entries, "rows")
        .and_then(StrictJsonValue::as_array)
        .ok_or_else(|| bad("rows"))?
        .iter()
        .map(texts)
        .collect::<Result<Vec<_>, _>>()?;
    let values = flash_fill::fill(&examples, &rows).map_err(from_engine)?;
    let mut out = String::from("{\"values\":[");
    for (i, v) in values.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        match v {
            Some(text) => push_text(&mut out, text),
            None => out.push_str("null"),
        }
    }
    out.push_str("]}");
    Ok(out)
}

fn opt_num_or(entries: &Entries, key: &str, default: f64) -> Result<f64, EasyOfficeError> {
    match StrictJsonValue::get_field(entries, key) {
        None => Ok(default),
        Some(v) => num(v, key),
    }
}

fn opt_bool_or(entries: &Entries, key: &str, default: bool) -> Result<bool, EasyOfficeError> {
    match StrictJsonValue::get_field(entries, key) {
        None | Some(StrictJsonValue::Null) => Ok(default),
        Some(StrictJsonValue::Bool(b)) => Ok(*b),
        Some(_) => Err(bad(key)),
    }
}

fn parse_rect(text: &str, default_sheet: &str) -> Result<SheetRect, EasyOfficeError> {
    let (sheet, [r1, c1, r2, c2]) = parse_ref(text, default_sheet)?;
    Ok(SheetRect {
        sheet,
        r1,
        c1,
        r2,
        c2,
    })
}

fn data_analysis_op(wb: &WorkbookEngine, entries: &Entries) -> Result<String, EasyOfficeError> {
    let sheet = str_field(entries, "sheet")?;
    let tool = AnalysisTool::parse(str_field(entries, "tool")?).ok_or_else(|| bad("tool"))?;
    let input_range = parse_rect(str_field(entries, "inputRange")?, sheet)?;
    let input_range_2 = EasyOfficeIpcRouter::optional_json_str(entries, "inputRange2")?
        .filter(|s| !s.trim().is_empty())
        .map(|s| parse_rect(s, sheet))
        .transpose()?;
    let interval_raw = opt_num_or(entries, "interval", 3.0)?;
    if interval_raw < 1.0 || interval_raw.fract() != 0.0 || interval_raw > 50_000.0 {
        return Err(bad("interval"));
    }
    let req = AnalysisRequest {
        tool,
        input_range,
        input_range_2,
        by_rows: opt_bool_or(entries, "byRows", false)?,
        labels: opt_bool_or(entries, "labels", false)?,
        alpha: opt_num_or(entries, "alpha", 0.05)?,
        confidence_pct: opt_num_or(entries, "confidencePct", 95.0)?,
        interval: interval_raw as usize,
        damping: opt_num_or(entries, "damping", 0.3)?,
        hypothesized_mean_diff: opt_num_or(entries, "hypothesizedMeanDiff", 0.0)?,
        chart_output: opt_bool_or(entries, "chartOutput", false)?,
    };
    let (_guard, cancel) = JobGuard::start(str_field(entries, "job")?)?;
    let result = match analysis::run_analysis(wb, &req, Some(&cancel)) {
        Ok(res) => res,
        Err(WhatIfError::Cancelled) => return Ok(CANCELLED.to_string()),
        Err(err) => return Err(from_engine(err)),
    };
    let mut out = String::from("{\"title\":");
    push_text(&mut out, &result.title);
    out.push_str(",\"rows\":[");
    for (r_idx, row) in result.rows.iter().enumerate() {
        if r_idx > 0 {
            out.push(',');
        }
        out.push('[');
        for (c_idx, cell) in row.iter().enumerate() {
            if c_idx > 0 {
                out.push(',');
            }
            match cell {
                AnalysisCell::Empty => out.push_str("null"),
                AnalysisCell::Header(s) => {
                    out.push_str("{\"h\":");
                    push_text(&mut out, s);
                    out.push('}');
                }
                AnalysisCell::Text(s) => {
                    out.push_str("{\"t\":");
                    push_text(&mut out, s);
                    out.push('}');
                }
                AnalysisCell::Number(v) => {
                    let clean = if *v == 0.0 { 0.0 } else { *v };
                    out.push_str("{\"n\":");
                    out.push_str(&clean.to_string());
                    out.push('}');
                }
            }
        }
        out.push(']');
    }
    out.push(']');
    if let Some(hint) = result.chart_hint {
        out.push_str(",\"chartHint\":{\"chartType\":");
        push_text(&mut out, hint.chart_type);
        out.push_str(",\"title\":");
        push_text(&mut out, &hint.title);
        out.push_str(&format!(
            ",\"r1\":{},\"c1\":{},\"r2\":{},\"c2\":{}}}",
            hint.r1, hint.c1, hint.r2, hint.c2
        ));
    }
    out.push('}');
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use easyoffice_sheet::whatif::solver::{SolveOutcome, SolveStatus};

    #[test]
    fn format_solve_outcome_sanitizes_non_finite_values_and_objective_to_json_null() {
        let problem = SolverProblem {
            objective: CellAddr::new("Sheet1", 0, 1).expect("objective"),
            goal: Goal::Max,
            variables: vec![
                CellAddr::new("Sheet1", 0, 0).expect("v0"),
                CellAddr::new("Sheet1", 1, 0).expect("v1"),
                CellAddr::new("Sheet1", 2, 0).expect("v2"),
                CellAddr::new("Sheet1", 3, 0).expect("v3"),
            ],
            constraints: Vec::new(),
            method: Method::Grg,
            assume_non_negative: true,
            options: SolverOptions::default(),
            include_report: false,
        };
        let outcome = SolveOutcome {
            status: SolveStatus::LimitReached,
            values: vec![f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1.5],
            objective: Some(f64::NAN),
            points: 3,
            report: None,
        };
        let json = format_solve_outcome(&problem, &outcome);
        let parsed = StrictJsonValue::parse(&json)
            .expect("serialized solve outcome must remain valid strict JSON");
        let obj = parsed.as_object().expect("json object");
        assert!(matches!(
            StrictJsonValue::get_field(obj, "objective"),
            Some(StrictJsonValue::Null)
        ));
        let vals = StrictJsonValue::get_field(obj, "values")
            .and_then(StrictJsonValue::as_array)
            .expect("values array");
        assert_eq!(vals.len(), 4);
        assert!(matches!(vals[0], StrictJsonValue::Null));
        assert!(matches!(vals[1], StrictJsonValue::Null));
        assert!(matches!(vals[2], StrictJsonValue::Null));
        assert_eq!(num(&vals[3], "v3").expect("finite num"), 1.5);
    }
}
