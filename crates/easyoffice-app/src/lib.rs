use crate::http_server::MAX_IPC_HTTP_BODY_BYTES;
use easyoffice_formats::{EasyOfficeError, StrictJsonValue};
use easyoffice_layout::{
    DesktopPlatform, DocumentPageLayout, OfficeModuleKind, PageOrientation, PdfStudioLayout,
    RibbonLayoutStyle, SlideDeckTheme, SlideStageLayout,
};
use easyoffice_sheet::{PackedCellCoordinate, WorkbookEngine};

pub mod benchmark;
mod benchmark_baselines;
pub mod benchmark_large;
pub mod benchmark_real;
pub mod cli_args;
mod convert_hwp;
mod convert_ipc;
mod convert_open;
mod convert_open_tables;
mod convert_password;
mod convert_structured;
mod convert_structured_doc;
mod convert_structured_encode;
mod convert_structured_loss;
pub mod copilot;
mod doc_compare_ipc;
#[cfg(test)]
mod editor_merge_tests;
mod eval_limit;
#[cfg(test)]
mod eval_limit_tests;
pub mod ffi;
pub mod http_server;
pub mod hwp_bundle;
pub mod inspect_cli;
mod layout_lint_json;
mod line_spacing_json;
mod native_package_ipc;
mod page_look_json;
mod page_setup_json;
#[cfg(test)]
mod perf_bench;
#[cfg(test)]
mod perf_bench_ooxml;
#[cfg(test)]
mod perf_bench_sheet;
mod pii_identifiers;
pub mod readback;
pub mod ribbon;
mod ribbon_session;
mod security_ipc;
pub mod self_test;
mod sheet_blockers_ipc;
mod sheet_calc_options_json;
mod sheet_cell_meta_ipc;
mod sheet_cell_styles_json;
mod sheet_chart_json;
mod sheet_default_font_json;
mod sheet_display;
mod sheet_filter_ipc;
mod sheet_filter_json;
mod sheet_format_ipc;
#[cfg(test)]
mod sheet_ipc_tests;
mod sheet_layout_json;
mod sheet_link_target_ipc;
#[cfg(test)]
mod sheet_links_ipc_tests;
mod sheet_links_json;
mod sheet_links_xls;
mod sheet_look_json;
mod sheet_media_notes_json;
mod sheet_names_ipc;
#[cfg(test)]
mod sheet_names_ipc_tests;
mod sheet_names_json;
mod sheet_page_json;
mod sheet_pdf_rules;
mod sheet_phonetic_json;
mod sheet_pivot_defs;
mod sheet_pivot_ipc;
mod sheet_pivot_json;
mod sheet_protect_ipc;
mod sheet_protect_json;
mod sheet_refs_ipc;
#[cfg(test)]
mod sheet_refs_ipc_tests;
#[cfg(test)]
mod sheet_rules_ipc_tests;
mod sheet_rules_json;
mod sheet_session;
mod sheet_shapes_json;
mod sheet_sort_ipc;
mod sheet_sparkline_json;
mod sheet_structure_ipc;
#[cfg(test)]
mod sheet_structure_ipc_tests;
mod sheet_table_column_ipc;
mod sheet_table_json;
mod sheet_view_json;
mod sheet_whatif_ipc;
mod sheet_whatif_json;
mod slide_action_json;
mod slide_comments_json;
mod slide_deck_json;
mod slide_ext_json;
mod slide_image_table;
mod slide_list_json;
mod slide_media_json;
mod slide_parity_json;
mod slide_picture_json;
mod slide_text_cols_json;
mod slide_transition_json;
pub mod smart_tools;
mod table_style_json;
mod webui_assets;

pub use benchmark::*;
pub use convert_hwp::{RichHwpWriter, RichThumbnailRenderer, ShellWriters};
pub use convert_structured::RichPdfRenderer;
pub use copilot::{
    ChunkSink, CopilotEventSink, CopilotHost, CopilotLlmClient, CopilotLlmRequest,
    CopilotStreamClient, CopilotStreamEvent,
};
pub use ffi::*;
pub use http_server::{
    serve_http_on_listener, serve_http_on_listener_with_handler, serve_webui, ConnectionSlotGuard,
    MAX_CONCURRENT_HTTP_THREADS, MAX_CONNECTION_DURATION,
};
pub use ribbon::*;
pub use self_test::run_self_test;
pub use sheet_session::close_sheet_sessions_of;
pub use smart_tools::*;

/// IPC router dispatching the 15 workspace commands to the pure Rust engines. Shared by the Windows
/// desktop shell (`crates/easyoffice-desktop`, in-process `ipc_dispatch`) and the `--serve`
/// developer preview (`POST /api/ipc`).
pub struct EasyOfficeIpcRouter;

impl EasyOfficeIpcRouter {
    pub fn dispatch(command: &str, payload: &str) -> Result<String, EasyOfficeError> {
        Self::dispatch_inner(command, payload, "", ShellWriters::default())
    }

    /// Like [`Self::dispatch`], tagging state the command creates with `owner` (a window label) so
    /// it can be released when that window closes (see [`close_sheet_sessions_of`]).
    pub fn dispatch_for_owner(
        command: &str,
        payload: &str,
        owner: &str,
    ) -> Result<String, EasyOfficeError> {
        Self::dispatch_inner(command, payload, owner, ShellWriters::default())
    }

    /// [`Self::dispatch`] for a host that can draw pages: a rich document converted to PDF is
    /// handed to `renderer` as HWPX instead of being written by the engine's text-only PDF
    /// writer (PD-167). The engine PDF stays the fallback when the renderer fails.
    pub fn dispatch_with_pdf_renderer(
        command: &str,
        payload: &str,
        renderer: &RichPdfRenderer<'_>,
    ) -> Result<String, EasyOfficeError> {
        let writers = ShellWriters {
            pdf: Some(renderer),
            ..ShellWriters::default()
        };
        Self::dispatch_inner(command, payload, "", writers)
    }

    /// [`Self::dispatch_for_owner`] with the writers of a host that has the Hangul layout core:
    /// the page renderer of [`Self::dispatch_with_pdf_renderer`] and the HWP 5.0 writer (PD-178),
    /// without which `.hwp` targets are refused.
    pub fn dispatch_for_owner_with_shell_writers(
        command: &str,
        payload: &str,
        owner: &str,
        writers: ShellWriters<'_>,
    ) -> Result<String, EasyOfficeError> {
        Self::dispatch_inner(command, payload, owner, writers)
    }

    fn dispatch_inner(
        command: &str,
        payload: &str,
        owner: &str,
        writers: ShellWriters<'_>,
    ) -> Result<String, EasyOfficeError> {
        // The same ceiling the HTTP server puts on a request body. The desktop shell calls this
        // directly, so the check lives here: no command decodes or parses what the server would
        // have refused.
        if payload.len() > MAX_IPC_HTTP_BODY_BYTES {
            return Err(EasyOfficeError::PayloadTooLarge {
                actual: payload.len(),
                max: MAX_IPC_HTTP_BODY_BYTES,
            });
        }
        match command {
            "get_workspace_bootstrap" => Self::handle_workspace_bootstrap(),
            "detect_format" => Self::handle_detect_format(payload),
            "evaluate_sheet" | "evaluate_sheet_formula" => {
                Self::handle_evaluate_sheet(payload, owner)
            }
            "evaluate_workbook_formula" => Self::handle_evaluate_workbook_formula(payload),
            "compute_layout" => Self::handle_compute_layout(payload),
            "audit_security" => Self::handle_audit_security(payload),
            "execute_ribbon_command" => Self::handle_execute_ribbon_command(payload),
            "undo_ribbon_command" => Self::handle_ribbon_history_step(payload, true),
            "redo_ribbon_command" => Self::handle_ribbon_history_step(payload, false),
            "switch_ribbon_style" => Self::handle_switch_ribbon_style(payload),
            "run_smart_assistant" => {
                Self::handle_run_smart_assistant(payload, writers.copilot_host())
            }
            "scrub_pii" => Self::handle_scrub_pii(payload),
            "convert_document_format" => Self::handle_convert_document_format(payload, writers),
            "get_ribbon_category_commands" => Self::handle_get_ribbon_category_commands(payload),
            "run_engine_benchmark" => Self::handle_run_engine_benchmark(payload),
            other => Err(EasyOfficeError::InvalidArgument(format!(
                "알 수 없는 IPC 명령입니다: {other}"
            ))),
        }
    }

    fn handle_workspace_bootstrap() -> Result<String, EasyOfficeError> {
        let platform = DesktopPlatform::current();
        let json = format!(
            concat!(
                "{{",
                "\"platform\":\"{}\",",
                "\"shortcutModifier\":\"{}\",",
                "\"appVersion\":\"{}\",",
                "\"sheetSessions\":true,",
                "\"openTabs\":[",
                "{{\"id\":\"tab-doc\",\"title\":\"분기_경영실적_보고서.docx\",\"module\":\"DOC\",\"isPinned\":true,\"isFavorite\":true}},",
                "{{\"id\":\"tab-hwp\",\"title\":\"행정안전부_기안문.hwpx\",\"module\":\"HWP\",\"isPinned\":true,\"isFavorite\":false}},",
                "{{\"id\":\"tab-sheet\",\"title\":\"예산집행_총괄표.xlsx\",\"module\":\"SHEET\",\"isPinned\":false,\"isFavorite\":true}},",
                "{{\"id\":\"tab-slide\",\"title\":\"전략기획_발표자료.pptx\",\"module\":\"SLIDE\",\"isPinned\":false,\"isFavorite\":false}},",
                "{{\"id\":\"tab-pdf\",\"title\":\"최종계약서_검토본.pdf\",\"module\":\"PDF\",\"isPinned\":false,\"isFavorite\":true}}",
                "]",
                "}}"
            ),
            platform.os_label(),
            platform.primary_shortcut_modifier(),
            env!("CARGO_PKG_VERSION"),
        );
        Ok(json)
    }

    fn json_sheet_name_or_default<'a>(raw: &'a str, fallback: &'a str) -> &'a str {
        if raw.trim().is_empty() {
            fallback
        } else {
            raw
        }
    }

    pub(crate) fn parse_rpc_json_object(
        payload: &str,
    ) -> Result<Vec<(String, StrictJsonValue)>, EasyOfficeError> {
        let clean = payload.strip_prefix('\u{FEFF}').unwrap_or(payload).trim();
        let root = StrictJsonValue::parse(clean)?;
        match root {
            StrictJsonValue::Object(entries) => Ok(entries),
            _ => Err(EasyOfficeError::InvalidArgument(
                "RPC JSON 페이로드 루트는 객체여야 합니다.".to_string(),
            )),
        }
    }

    pub(crate) fn optional_json_str<'a>(
        entries: &'a [(String, StrictJsonValue)],
        key: &str,
    ) -> Result<Option<&'a str>, EasyOfficeError> {
        match StrictJsonValue::get_field(entries, key) {
            None | Some(StrictJsonValue::Null) => Ok(None),
            Some(StrictJsonValue::Str(s)) => Ok(Some(s.as_str())),
            Some(_) => Err(EasyOfficeError::InvalidArgument(format!(
                "JSON 필드 '{key}'는 문자열이어야 합니다."
            ))),
        }
    }

    pub(crate) fn resolve_default_sheet_from_entries(
        entries: &[(String, StrictJsonValue)],
    ) -> Result<String, EasyOfficeError> {
        if let Some(s) = Self::optional_json_str(entries, "sheet")? {
            if !s.trim().is_empty() {
                return Ok(s.to_string());
            }
        }
        if let Some(sheets_val) = StrictJsonValue::get_field(entries, "sheets") {
            let sheet_items = sheets_val.as_array().ok_or_else(|| {
                EasyOfficeError::InvalidArgument(
                    "JSON 'sheets' 필드는 문자열 배열이어야 합니다.".to_string(),
                )
            })?;
            let mut first_sheet: Option<String> = None;
            for s_item in sheet_items {
                let s_name = s_item.as_str().ok_or_else(|| {
                    EasyOfficeError::InvalidArgument(
                        "JSON 'sheets' 항목은 문자열이어야 합니다.".to_string(),
                    )
                })?;
                if s_name.trim().is_empty() {
                    return Err(EasyOfficeError::InvalidArgument(
                        "JSON 'sheets' 항목은 비어 있거나 공백만일 수 없습니다.".to_string(),
                    ));
                }
                if first_sheet.is_none() {
                    first_sheet = Some(s_name.to_string());
                }
            }
            return Ok(first_sheet.unwrap_or_default());
        }
        Ok("Sheet1".to_string())
    }

    pub(crate) fn build_workbook_from_json_entries(
        entries: &[(String, StrictJsonValue)],
        default_sheet: &str,
    ) -> Result<WorkbookEngine, EasyOfficeError> {
        Self::build_workbook_and_omitted_pivots(entries, default_sheet).map(|(wb, _)| wb)
    }

    fn build_workbook_and_omitted_pivots(
        entries: &[(String, StrictJsonValue)],
        default_sheet: &str,
    ) -> Result<(WorkbookEngine, sheet_pivot_defs::OmittedPivotsBySheet), EasyOfficeError> {
        let mut wb = WorkbookEngine::new();
        let explicit_sheets_val = StrictJsonValue::get_field(entries, "sheets");
        if let Some(sheets_val) = explicit_sheets_val {
            let sheet_items = sheets_val.as_array().ok_or_else(|| {
                EasyOfficeError::InvalidArgument(
                    "JSON 'sheets' 필드는 문자열 배열이어야 합니다.".to_string(),
                )
            })?;
            for s_item in sheet_items {
                let s_name = s_item.as_str().ok_or_else(|| {
                    EasyOfficeError::InvalidArgument(
                        "JSON 'sheets' 항목은 문자열이어야 합니다.".to_string(),
                    )
                })?;
                if s_name.trim().is_empty() {
                    return Err(EasyOfficeError::InvalidArgument(
                        "JSON 'sheets' 항목은 비어 있거나 공백만일 수 없습니다.".to_string(),
                    ));
                }
                wb.try_add_sheet(s_name)?;
            }
        } else if !default_sheet.trim().is_empty() {
            wb.try_add_sheet(default_sheet)?;
        }
        struct EvalInputCell {
            sheet: String,
            addr: String,
            val: String,
            kind: Option<easyoffice_formats::CellValueKind>,
            ph: Option<String>,
        }
        let mut input_cells: Vec<EvalInputCell> = Vec::new();
        if let Some(cells_val) = StrictJsonValue::get_field(entries, "cells") {
            let cells = cells_val.as_array().ok_or_else(|| {
                EasyOfficeError::InvalidArgument(
                    "JSON 'cells' 필드는 배열이어야 합니다.".to_string(),
                )
            })?;
            for item in cells {
                let c_entries = item.as_object().ok_or_else(|| {
                    EasyOfficeError::InvalidArgument(
                        "JSON 'cells' 항목은 객체여야 합니다.".to_string(),
                    )
                })?;
                let raw_sh = Self::optional_json_str(c_entries, "sheet")?.unwrap_or(default_sheet);
                let sh = Self::json_sheet_name_or_default(raw_sh, default_sheet);
                let addr = Self::optional_json_str(c_entries, "cell")?
                    .unwrap_or("")
                    .trim();
                if addr.is_empty() {
                    return Err(EasyOfficeError::InvalidArgument(
                        "JSON 'cells' 항목에 비어 있지 않은 'cell' 주소가 필요합니다.".to_string(),
                    ));
                }
                let kind =
                    sheet_session::parse_cell_kind_tag(Self::optional_json_str(c_entries, "t")?)?;
                let ph = sheet_phonetic_json::checked_eval_phonetic(Self::optional_json_str(
                    c_entries, "ph",
                )?)?;
                let val = match StrictJsonValue::get_field(c_entries, "value") {
                    None => String::new(),
                    Some(v) => v.to_scalar_string().ok_or_else(|| {
                        EasyOfficeError::InvalidArgument(
                            "JSON 셀 'value'는 문자열·숫자·불리언·null 스칼라여야 합니다."
                                .to_string(),
                        )
                    })?,
                };
                input_cells.push(EvalInputCell {
                    sheet: sh.to_string(),
                    addr: addr.to_string(),
                    val,
                    kind,
                    ph,
                });
            }
        }
        let has_explicit_sheets = explicit_sheets_val.is_some();
        if !has_explicit_sheets {
            for cell in &input_cells {
                if !cell.sheet.trim().is_empty() {
                    wb.try_add_sheet(&cell.sheet)?;
                }
            }
        }
        // The tables come before the cells: a structured reference compiles against them once, where tables set after
        // the cells would compile again every formula that names a table each time one sheet's tables are set (PD-225).
        for (name, field) in sheet_table_json::tables_by_sheet(entries)? {
            if wb.sheet(&name).is_none() {
                continue;
            }
            match field.tables {
                Some(tables) => wb.set_tables(&name, tables)?,
                None => {
                    if let Some(sheet) = wb.sheet_mut(&name) {
                        sheet.set_spill_tables(field.boxes);
                    }
                }
            }
        }
        // The pivot tables `GETPIVOTDATA` finds (PD-292). The sheets that are not in the request are left out, as for tables.
        let mut omitted_pivots = Vec::new();
        for (name, pivots) in sheet_pivot_defs::pivots_by_sheet(entries)? {
            let canonical = wb
                .sheet_names()
                .into_iter()
                .find(|s| WorkbookEngine::is_same_sheet_identity(s, &name))
                .map(str::to_string);
            if let Some(canonical) = canonical {
                if !pivots.omitted.is_empty() {
                    omitted_pivots.push((canonical, pivots.omitted));
                }
                wb.set_pivot_tables(&name, pivots.defs)?;
            }
        }
        for cell in input_cells {
            if let Some(sheet) = wb.sheet_mut(&cell.sheet) {
                let coord = PackedCellCoordinate::parse_a1(&cell.addr)?;
                sheet.set_cell_typed_with_phonetic_coord(
                    coord,
                    cell.val,
                    cell.kind,
                    cell.ph.as_deref(),
                );
            }
        }
        let names = sheet_names_json::names_field(entries)?;
        if !names.is_empty() {
            wb.set_names_lenient(&names);
        }
        for (name, merges) in sheet_layout_json::merges_by_sheet(entries)? {
            if let Some(sheet) = wb.sheet_mut(&name) {
                sheet.set_spill_merges(merges);
            }
        }
        // The rows the sheets hide, for `SUBTOTAL` and `AGGREGATE` (PD-232). Set before the first calculation, which comes later.
        for (name, (hidden, filtered)) in sheet_layout_json::hidden_rows_by_sheet(entries)? {
            if let Some(sheet) = wb.sheet_mut(&name) {
                sheet.set_hidden_rows(hidden, filtered);
            }
        }
        sheet_cell_meta_ipc::apply_stateless_meta(&mut wb, entries)?;
        Ok((wb, omitted_pivots))
    }

    fn handle_evaluate_sheet(payload: &str, owner: &str) -> Result<String, EasyOfficeError> {
        if let Some(fast) = sheet_session::try_fast_sheet_session_borrowed(payload, owner)? {
            return Ok(fast);
        }
        let entries = Self::parse_rpc_json_object(payload)?;
        // The request calculates, formats and filters in the workbook's date system (PD-264).
        let _date_system = easyoffice_sheet::enter_date_system(matches!(
            StrictJsonValue::get_field(&entries, "date1904"),
            Some(StrictJsonValue::Bool(true))
        ));
        let _calc_options = sheet_calc_options_json::enter_from_json(&entries)?;
        if let Some(action) = Self::optional_json_str(&entries, "sessionAction")? {
            return Self::handle_sheet_session_action(action, &entries, owner);
        }
        if readback::is_inspect_action(Self::optional_json_str(&entries, "action")?) {
            return readback::inspect_stateless_sheet(&entries);
        }
        let default_sh_owned = Self::resolve_default_sheet_from_entries(&entries)?;
        let default_sh = default_sh_owned.as_str();
        let anchor_coord = Self::resolve_optional_anchor_coord(&entries)?;
        let (wb, omitted_pivots) = Self::build_workbook_and_omitted_pivots(&entries, default_sh)?;
        if let Some(targets_val) = StrictJsonValue::get_field(&entries, "targets") {
            let targets = targets_val.as_array().ok_or_else(|| {
                EasyOfficeError::InvalidArgument(
                    "JSON 'targets' 필드는 배열이어야 합니다.".to_string(),
                )
            })?;
            if !targets.is_empty() {
                let mut requests: Vec<(&str, &str)> = Vec::with_capacity(targets.len());
                for item in targets {
                    let t_entries = item.as_object().ok_or_else(|| {
                        EasyOfficeError::InvalidArgument(
                            "JSON 'targets' 항목은 객체여야 합니다.".to_string(),
                        )
                    })?;
                    let sh = Self::json_sheet_name_or_default(
                        Self::optional_json_str(t_entries, "sheet")?.unwrap_or(default_sh),
                        default_sh,
                    );
                    let expr = Self::optional_json_str(t_entries, "cell")?
                        .unwrap_or("")
                        .trim();
                    if expr.is_empty() {
                        return Err(EasyOfficeError::InvalidArgument(
                            "JSON 'targets' 항목에 비어 있지 않은 'cell' 필드가 필요합니다."
                                .to_string(),
                        ));
                    }
                    requests.push((sh, expr));
                }
                let batch = eval_limit::evaluate(&wb, &requests, anchor_coord);
                return Ok(sheet_pivot_defs::with_omitted_pivots(
                    eval_limit::answer(&requests, &batch),
                    &omitted_pivots,
                ));
            }
        }
        let default_cell_label = anchor_coord
            .map(PackedCellCoordinate::to_a1)
            .unwrap_or_else(|| "A1".to_string());
        let expr_raw = match Self::optional_json_str(&entries, "expr")? {
            Some(s) => Some(s),
            None => Self::optional_json_str(&entries, "query")?,
        };
        let expr = match expr_raw.map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => s,
            None => default_cell_label.as_str(),
        };
        let requests = [(default_sh, expr)];
        let batch = eval_limit::evaluate(&wb, &requests, anchor_coord);
        Ok(sheet_pivot_defs::with_omitted_pivots(
            eval_limit::answer(&requests, &batch),
            &omitted_pivots,
        ))
    }

    fn handle_compute_layout(payload: &str) -> Result<String, EasyOfficeError> {
        let mode = payload.trim();
        let orientation = if mode.eq_ignore_ascii_case("landscape") {
            PageOrientation::Landscape
        } else {
            PageOrientation::Portrait
        };
        let doc_layout = DocumentPageLayout::compute(orientation, 2, 54.0)?;
        let slide_layout = SlideStageLayout::new(SlideDeckTheme::SignatureLavender);
        let pdf_layout = PdfStudioLayout::compute("승인필");

        Ok(format!(
            concat!(
                "{{",
                "\"document\":{{\"widthPt\":{:.1},\"heightPt\":{:.1},\"columnCount\":{},\"columnWidthPt\":{:.1}}},",
                "\"slide\":{{\"stageWidthPt\":{:.1},\"stageHeightPt\":{:.1},\"lowerZoneMinY\":{:.1}}},",
                "\"pdf\":{{\"minVisibleY\":{:.1},\"maxVisibleY\":{:.1},\"stamp\":\"{}\"}}",
                "}}"
            ),
            doc_layout.page_width_pt,
            doc_layout.page_height_pt,
            doc_layout.column_count,
            doc_layout.column_width_pt,
            slide_layout.stage_width_pt,
            slide_layout.stage_height_pt,
            slide_layout.lower_element_zone_min_y,
            PdfStudioLayout::MIN_VISIBLE_Y,
            PdfStudioLayout::MAX_VISIBLE_Y,
            Self::escape_json_str(&pdf_layout.stamp_label)
        ))
    }

    fn format_ribbon_state_json(
        state: &RibbonWorkspaceState,
        summary: &str,
        can_undo: bool,
        can_redo: bool,
    ) -> String {
        let badge = state.active_contextual_tool().badge_title();
        let active_mod = match state.active_module {
            OfficeModuleKind::Document => "DOC",
            OfficeModuleKind::Hwp => "HWP",
            OfficeModuleKind::Sheet => "SHEET",
            OfficeModuleKind::Slide => "SLIDE",
            OfficeModuleKind::Pdf => "PDF",
        };
        let ribbon_style = match state.ribbon_style {
            RibbonLayoutStyle::HangulHwp => "hangul",
            RibbonLayoutStyle::StandardOffice => "standard",
        };
        format!(
            concat!(
                "{{",
                "\"commandId\":\"{}\",",
                "\"summary\":\"{}\",",
                "\"contextualBadge\":\"{}\",",
                "\"activeModule\":\"{}\",",
                "\"ribbonStyle\":\"{}\",",
                "\"catalogCount\":140,",
                "\"isBold\":{},",
                "\"isItalic\":{},",
                "\"isUnderline\":{},",
                "\"stylePresetIndex\":{},",
                "\"insertedTableCount\":{},",
                "\"insertedChartCount\":{},",
                "\"insertedShapeCount\":{},",
                "\"insertedLinkCount\":{},",
                "\"paperSize\":\"{}\",",
                "\"columnCount\":{},",
                "\"isLandscape\":{},",
                "\"marginPresetIndex\":{},",
                "\"autosumAppliedCount\":{},",
                "\"formulaWizardOpen\":{},",
                "\"sortAscending\":{},",
                "\"validationGuardEnabled\":{},",
                "\"tocGenerated\":{},",
                "\"footnoteCount\":{},",
                "\"mailMergeAppliedCount\":{},",
                "\"tableFormulaEvaluatedCount\":{},",
                "\"manuscriptGridEnabled\":{},",
                "\"approvalHeaderEnabled\":{},",
                "\"clickHereFieldCount\":{},",
                "\"doubleDiagonalBorderEnabled\":{},",
                "\"pivotSummaryEnabled\":{},",
                "\"conditionalFormatEnabled\":{},",
                "\"freezePanesEnabled\":{},",
                "\"masterLayoutIndex\":{},",
                "\"snapGuideEnabled\":{},",
                "\"slideTransitionIndex\":{},",
                "\"presenterModeActive\":{},",
                "\"pdfHighlightCount\":{},",
                "\"pdfRotationDegrees\":{},",
                "\"pdfSplitMergeCount\":{},",
                "\"pdfConvertedToOfficeCount\":{},",
                "\"trackChangesEnabled\":{},",
                "\"reviewCommentCount\":{},",
                "\"securityVerifiedCount\":{},",
                "\"statsInspectedCount\":{},",
                "\"splitViewEnabled\":{},",
                "\"ribbonCollapsed\":{},",
                "\"darkThemeEnabled\":{},",
                "\"zoomPercent\":{},",
                "\"executedCount\":{},",
                "\"canUndo\":{},",
                "\"canRedo\":{}",
                "}}"
            ),
            Self::escape_json_str(&state.last_command_id),
            Self::escape_json_str(summary),
            Self::escape_json_str(badge),
            active_mod,
            ribbon_style,
            state.is_bold,
            state.is_italic,
            state.is_underline,
            state.style_preset_index,
            state.inserted_table_count,
            state.inserted_chart_count,
            state.inserted_shape_count,
            state.inserted_link_count,
            Self::escape_json_str(&state.paper_size),
            state.column_count,
            state.is_landscape,
            state.margin_preset_index,
            state.autosum_applied_count,
            state.formula_wizard_open,
            state.sort_ascending,
            state.validation_guard_enabled,
            state.toc_generated,
            state.footnote_count,
            state.mail_merge_applied_count,
            state.table_formula_evaluated_count,
            state.manuscript_grid_enabled,
            state.approval_header_enabled,
            state.click_here_field_count,
            state.double_diagonal_border_enabled,
            state.pivot_summary_enabled,
            state.conditional_format_enabled,
            state.freeze_panes_enabled,
            state.master_layout_index,
            state.snap_guide_enabled,
            state.slide_transition_index,
            state.presenter_mode_active,
            state.pdf_highlight_count,
            state.pdf_rotation_degrees,
            state.pdf_split_merge_count,
            state.pdf_converted_to_office_count,
            state.track_changes_enabled,
            state.review_comment_count,
            state.security_verified_count,
            state.stats_inspected_count,
            state.split_view_enabled,
            state.ribbon_collapsed,
            state.dark_theme_enabled,
            state.zoom_percent,
            state.executed_count,
            can_undo,
            can_redo
        )
    }

    fn handle_switch_ribbon_style(payload: &str) -> Result<String, EasyOfficeError> {
        let trimmed = payload.strip_prefix('\u{FEFF}').unwrap_or(payload).trim();
        let (raw_style, session_id) = if trimmed.starts_with('{') {
            let entries = Self::parse_rpc_json_object(trimmed)?;
            let style = Self::optional_json_str(&entries, "style")?
                .unwrap_or("")
                .trim()
                .to_string();
            (style, ribbon_session::session_id_from_entries(&entries)?)
        } else {
            (
                trimmed.to_string(),
                ribbon_session::DEFAULT_RIBBON_SESSION_ID.to_string(),
            )
        };
        let style = match raw_style.to_ascii_lowercase().as_str() {
            "hangul" | "hwp" | "hangul_hwp" | "한글" => RibbonLayoutStyle::HangulHwp,
            "standard" | "standard_office" | "표준" => RibbonLayoutStyle::StandardOffice,
            other => {
                return Err(EasyOfficeError::InvalidArgument(format!(
                    "지원하지 않는 리본 레이아웃 모드입니다: {other}"
                )))
            }
        };
        ribbon_session::set_session_ribbon_style(&session_id, style);
        let cats = style
            .category_titles()
            .iter()
            .map(|c| format!("\"{}\"", Self::escape_json_str(c)))
            .collect::<Vec<_>>()
            .join(",");
        Ok(format!(
            "{{\"style\":\"{}\",\"categories\":[{}]}}",
            Self::escape_json_str(style.display_name()),
            cats
        ))
    }

    fn handle_run_smart_assistant(
        payload: &str,
        host: CopilotHost<'_>,
    ) -> Result<String, EasyOfficeError> {
        let trimmed = payload
            .strip_prefix('\u{FEFF}')
            .unwrap_or(payload)
            .trim_start();
        let text_owned: Option<String> = if trimmed.starts_with('{') {
            if let Ok(entries) = Self::parse_rpc_json_object(trimmed) {
                if let Some(action) = StrictJsonValue::get_str(&entries, "action") {
                    if action.starts_with("copilot_") {
                        return copilot::handle_copilot_ipc_entries(action, &entries, host);
                    }
                    if action == "compare_documents" {
                        return doc_compare_ipc::handle_compare_documents(&entries);
                    }
                }
                match StrictJsonValue::get_field(&entries, "text") {
                    Some(StrictJsonValue::Str(s)) => Some(s.clone()),
                    _ => None,
                }
            } else {
                None
            }
        } else {
            None
        };
        let doc_text = text_owned.as_deref().unwrap_or(payload);
        let paragraphs: Vec<String> = doc_text
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let summary = LocalSmartAssistant::summarize_document(&paragraphs, 2);
        let diag = LocalSmartAssistant::diagnose_writing(doc_text);
        let actions = LocalSmartAssistant::extract_action_items(&paragraphs);
        let summary_json = summary
            .iter()
            .map(|s| format!("\"{}\"", Self::escape_json_str(s)))
            .collect::<Vec<_>>()
            .join(",");
        let suggestions_json = diag
            .suggestions
            .iter()
            .map(|s| format!("\"{}\"", Self::escape_json_str(s)))
            .collect::<Vec<_>>()
            .join(",");
        let actions_json = actions
            .iter()
            .map(|a| format!("\"{}\"", Self::escape_json_str(a)))
            .collect::<Vec<_>>()
            .join(",");
        Ok(format!(
            concat!(
                "{{",
                "\"summaryCount\":{},",
                "\"charCount\":{},",
                "\"wordCount\":{},",
                "\"sentenceCount\":{},",
                "\"readingTimeSeconds\":{},",
                "\"actionItemCount\":{},",
                "\"suggestionCount\":{},",
                "\"summaryLines\":[{}],",
                "\"styleSuggestions\":[{}],",
                "\"actionItems\":[{}]",
                "}}"
            ),
            summary.len(),
            diag.char_count,
            diag.word_count,
            diag.sentence_count,
            diag.reading_time_seconds,
            actions.len(),
            diag.suggestions.len(),
            summary_json,
            suggestions_json,
            actions_json
        ))
    }

    fn resolve_optional_anchor_coord(
        entries: &[(String, StrictJsonValue)],
    ) -> Result<Option<PackedCellCoordinate>, EasyOfficeError> {
        let Some(raw) = Self::optional_json_str(entries, "cell")? else {
            return Ok(None);
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        PackedCellCoordinate::parse_a1(trimmed)
            .map(Some)
            .map_err(|_| {
                EasyOfficeError::InvalidArgument(format!(
                    "유효하지 않은 셀 좌표('cell'): {trimmed}"
                ))
            })
    }

    fn handle_evaluate_workbook_formula(payload: &str) -> Result<String, EasyOfficeError> {
        let entries = Self::parse_rpc_json_object(payload)?;
        let active_sheet_owned = Self::resolve_default_sheet_from_entries(&entries)?;
        let active_sheet = active_sheet_owned.as_str();
        let anchor_coord = Self::resolve_optional_anchor_coord(&entries)?;
        let default_cell_label = anchor_coord
            .map(PackedCellCoordinate::to_a1)
            .unwrap_or_else(|| "A1".to_string());
        let expr = Self::optional_json_str(&entries, "expr")?
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(default_cell_label.as_str());
        let wb = Self::build_workbook_from_json_entries(&entries, active_sheet)?;
        let requests = [(active_sheet, expr)];
        let batch = eval_limit::evaluate(&wb, &requests, anchor_coord);
        let value = if batch.is_unreached(0) {
            "null".to_string()
        } else {
            format!(
                "\"{}\"",
                Self::escape_json_str(&batch.values[0].to_display_string())
            )
        };
        Ok(eval_limit::with_timed_out(
            format!(
                "{{\"sheet\":\"{}\",\"formula\":\"{}\",\"value\":{value},\"circular\":{}}}",
                Self::escape_json_str(active_sheet),
                Self::escape_json_str(expr),
                batch.circular
            ),
            batch.timed_out,
        ))
    }

    fn handle_run_engine_benchmark(payload: &str) -> Result<String, EasyOfficeError> {
        let iters = payload.trim().parse::<usize>().unwrap_or(5).clamp(3, 25);
        let mut report = run_deterministic_benchmarks(iters);
        report.real_paths = benchmark_real::run_real_path_benchmarks();
        report.all_equivalent &= report.real_paths.iter().all(|r| r.equivalence_verified);
        Ok(report.to_json())
    }

    pub fn escape_json_str(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        Self::escape_json_into(&mut out, s);
        out
    }

    /// Appends `s` with the JSON string escapes applied (`serde_json`, see `json_out`).
    pub fn escape_json_into(out: &mut String, s: &str) {
        easyoffice_formats::json_out::escape_json_into(out, s);
    }

    pub(crate) fn decode_hex(hex: &str) -> Result<Vec<u8>, EasyOfficeError> {
        const HEX_LUT: [u8; 256] = {
            let mut lut = [0xFFu8; 256];
            let mut i = b'0';
            while i <= b'9' {
                lut[i as usize] = i - b'0';
                i += 1;
            }
            let mut i = b'a';
            while i <= b'f' {
                lut[i as usize] = i - b'a' + 10;
                i += 1;
            }
            let mut i = b'A';
            while i <= b'F' {
                lut[i as usize] = i - b'A' + 10;
                i += 1;
            }
            lut
        };

        let bytes = hex.as_bytes();
        if !bytes.iter().any(|b| b.is_ascii_whitespace()) {
            if !bytes.len().is_multiple_of(2) {
                return Err(EasyOfficeError::InvalidArgument(
                    "16진수 문자열 길이가 짝수가 아닙니다.".to_string(),
                ));
            }
            let mut out = Vec::with_capacity(bytes.len() / 2);
            for &[b0, b1] in bytes.as_chunks::<2>().0 {
                let hi = HEX_LUT[b0 as usize];
                let lo = HEX_LUT[b1 as usize];
                if (hi | lo) == 0xFF {
                    return Err(EasyOfficeError::InvalidArgument(
                        "유효하지 않은 16진수 문자입니다.".to_string(),
                    ));
                }
                out.push((hi << 4) | lo);
            }
            return Ok(out);
        }

        let cleaned: Vec<u8> = bytes
            .iter()
            .copied()
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        if !cleaned.len().is_multiple_of(2) {
            return Err(EasyOfficeError::InvalidArgument(
                "16진수 문자열 길이가 짝수가 아닙니다.".to_string(),
            ));
        }
        let mut out = Vec::with_capacity(cleaned.len() / 2);
        for &[b0, b1] in cleaned.as_chunks::<2>().0 {
            let hi = HEX_LUT[b0 as usize];
            let lo = HEX_LUT[b1 as usize];
            if (hi | lo) == 0xFF {
                return Err(EasyOfficeError::InvalidArgument(
                    "유효하지 않은 16진수 문자입니다.".to_string(),
                ));
            }
            out.push((hi << 4) | lo);
        }
        Ok(out)
    }

    pub fn encode_base64(bytes: &[u8]) -> String {
        easyoffice_formats::base64_codec::encode(bytes)
    }

    pub fn decode_base64(input: &str) -> Option<Vec<u8>> {
        easyoffice_formats::PdfSerializer::decode_base64_bytes(input)
    }
}
