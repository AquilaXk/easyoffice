//! Workbook calculation options (`CalcMode`, `CalcOptions`) shared across XLSX, BIFF8 XLS, and ODS
//! (PD-309).
//!
//! Clean-room implementation directly from:
//! - ECMA-376 Part 1 `§18.2.2` (`<calcPr>`)
//! - MS-XLS `§2.4.32` (`CALCCOUNT 0x000C`), `§2.4.33` (`CALCMODE 0x000D`),
//!   `§2.4.85` (`DELTA 0x0010`), `§2.4.147` (`ITERATION 0x0011`), `§2.4.241` (`SAVERECALC 0x005F`)
//! - OASIS ODF 1.2/1.3 `§9.4.6-9.4.9` (`<table:iteration>`) and `settings.xml`

use std::fmt::Write;

use crate::ole2_codec::{read_u16_le, read_u64_le};
use crate::rtf_xml_helpers::{extract_attr_from_fragment, extract_tags_or_self_closing_with_attrs};

/// Maximum MS-XLS `CALCCOUNT` / OOXML `iterateCount` (MS-XLS §2.4.32, UI ceiling 32,767).
pub const MAX_ITERATE_COUNT: u16 = 32_767;
/// Default iteration limit matching standard spreadsheet defaults.
pub const DEFAULT_ITERATE_COUNT: u16 = 100;
/// Upper finite bound on `iterateDelta`.
pub const MAX_ITERATE_DELTA: f64 = 1e100;
/// Default convergence tolerance (`0.001`).
pub const DEFAULT_ITERATE_DELTA: f64 = 0.001;

pub(crate) const BIFF8_CALCCOUNT: u16 = 0x000C;
pub(crate) const BIFF8_CALCMODE: u16 = 0x000D;
pub(crate) const BIFF8_DELTA: u16 = 0x0010;
pub(crate) const BIFF8_ITERATION: u16 = 0x0011;
pub(crate) const BIFF8_SAVERECALC: u16 = 0x005F;

const OOO_CONFIG_NAME: &str = "ooo:configuration-settings";

const MASK_CALCCOUNT: u8 = 1 << 0;
const MASK_CALCMODE: u8 = 1 << 1;
const MASK_ITERATION: u8 = 1 << 2;
const MASK_DELTA: u8 = 1 << 3;
const MASK_SAVERECALC: u8 = 1 << 4;

/// Workbook formula calculation mode (`수식 > 계산 옵션`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalcMode {
    /// Automatic recalculation (`calcMode="auto"`, `CALCMODE=1`).
    #[default]
    Auto,
    /// Automatic except data tables (`calcMode="autoNoTable"`, `CALCMODE=-1`).
    AutoNoTable,
    /// Manual recalculation (`calcMode="manual"`, `CALCMODE=0`).
    Manual,
}

impl CalcMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::AutoNoTable => "autoNoTable",
            Self::Manual => "manual",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "auto" => Some(Self::Auto),
            "autoNoTable" => Some(Self::AutoNoTable),
            "manual" => Some(Self::Manual),
            _ => None,
        }
    }
}

/// Workbook calculation properties attached to the first [`crate::SheetStyling`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CalcOptions {
    pub mode: CalcMode,
    pub calc_on_save: bool,
    pub full_calc_on_load: bool,
    pub iterate: bool,
    pub iterate_count: u16,
    pub iterate_delta: f64,
}

impl Default for CalcOptions {
    fn default() -> Self {
        Self {
            mode: CalcMode::Auto,
            calc_on_save: true,
            full_calc_on_load: false,
            iterate: false,
            iterate_count: DEFAULT_ITERATE_COUNT,
            iterate_delta: DEFAULT_ITERATE_DELTA,
        }
    }
}

impl CalcOptions {
    #[inline]
    pub fn valid_iterate_count(count: u16) -> bool {
        (1..=MAX_ITERATE_COUNT).contains(&count)
    }

    #[inline]
    pub fn valid_iterate_delta(delta: f64) -> bool {
        delta.is_finite() && (0.0..=MAX_ITERATE_DELTA).contains(&delta)
    }

    pub fn within_bounds(&self) -> bool {
        Self::valid_iterate_count(self.iterate_count)
            && Self::valid_iterate_delta(self.iterate_delta)
    }

    #[inline]
    fn delta_is_default(delta: f64) -> bool {
        (delta - DEFAULT_ITERATE_DELTA).abs() <= 1e-15
    }

    pub fn is_default(&self) -> bool {
        self.mode == CalcMode::Auto
            && self.calc_on_save
            && !self.full_calc_on_load
            && !self.iterate
            && self.iterate_count == DEFAULT_ITERATE_COUNT
            && Self::delta_is_default(self.iterate_delta)
    }

    #[inline]
    pub fn has_non_default_iteration(&self) -> bool {
        self.iterate
            || self.iterate_count != DEFAULT_ITERATE_COUNT
            || !Self::delta_is_default(self.iterate_delta)
    }

    #[inline]
    pub fn has_non_default_settings(&self) -> bool {
        self.mode != CalcMode::Auto || !self.calc_on_save || self.full_calc_on_load
    }

    /// Normalizes `-0.0` to `+0.0` while validating finite range.
    #[inline]
    pub fn sanitized_delta(delta: f64) -> Option<f64> {
        Self::valid_iterate_delta(delta).then_some(if delta == 0.0 { 0.0 } else { delta })
    }
}

#[inline]
fn xml_bool_true(raw: &str) -> bool {
    matches!(raw.trim(), "1" | "true")
}

#[inline]
fn xml_bool_false(raw: &str) -> bool {
    matches!(raw.trim(), "0" | "false")
}

/// Formats `<calcPr .../>` for `xl/workbook.xml`.
pub(crate) fn xlsx_calc_pr_xml(opts: &CalcOptions) -> String {
    let mut xml = String::from(r#"<calcPr calcId="191029""#);
    if opts.mode != CalcMode::Auto {
        let _ = write!(xml, r#" calcMode="{}""#, opts.mode.as_str());
    }
    if opts.mode != CalcMode::Manual || opts.full_calc_on_load {
        xml.push_str(r#" fullCalcOnLoad="1""#);
    }
    if !opts.calc_on_save {
        xml.push_str(r#" calcOnSave="0""#);
    }
    if opts.iterate {
        xml.push_str(r#" iterate="1""#);
    }
    if opts.iterate_count != DEFAULT_ITERATE_COUNT
        && CalcOptions::valid_iterate_count(opts.iterate_count)
    {
        let _ = write!(xml, r#" iterateCount="{}""#, opts.iterate_count);
    }
    if !CalcOptions::delta_is_default(opts.iterate_delta) {
        if let Some(d) = CalcOptions::sanitized_delta(opts.iterate_delta) {
            let _ = write!(xml, r#" iterateDelta="{d}""#);
        }
    }
    xml.push_str("/>");
    xml
}

/// Parses `<calcPr>` from `xl/workbook.xml` with fail-closed validation on out-of-range fields.
pub(crate) fn read_xlsx_calc_options(wb_xml: &str) -> CalcOptions {
    let mut opts = CalcOptions::default();
    let Some((attrs, _)) = extract_tags_or_self_closing_with_attrs(wb_xml, "calcPr")
        .into_iter()
        .next()
    else {
        return opts;
    };
    if let Some(mode) = extract_attr_from_fragment(attrs, "calcMode").and_then(CalcMode::parse) {
        opts.mode = mode;
    }
    if let Some(save) = extract_attr_from_fragment(attrs, "calcOnSave") {
        if xml_bool_false(save) {
            opts.calc_on_save = false;
        }
    }
    if opts.mode == CalcMode::Manual {
        if let Some(load) = extract_attr_from_fragment(attrs, "fullCalcOnLoad") {
            opts.full_calc_on_load = xml_bool_true(load);
        }
    }
    if let Some(iter) = extract_attr_from_fragment(attrs, "iterate") {
        opts.iterate = xml_bool_true(iter);
    }
    if let Some(count) = extract_attr_from_fragment(attrs, "iterateCount")
        .and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|&c| CalcOptions::valid_iterate_count(c))
    {
        opts.iterate_count = count;
    }
    if let Some(delta) = extract_attr_from_fragment(attrs, "iterateDelta")
        .and_then(|s| s.trim().parse::<f64>().ok())
        .and_then(CalcOptions::sanitized_delta)
    {
        opts.iterate_delta = delta;
    }
    opts
}

/// Emits MS-XLS `CALCCOUNT`, `CALCMODE`, `ITERATION`, `DELTA`, `SAVERECALC` in worksheet order
/// right after Worksheet `BOF`.
pub(crate) fn write_biff8_calc_records(out: &mut Vec<u8>, opts: &CalcOptions) {
    let count = if CalcOptions::valid_iterate_count(opts.iterate_count) {
        opts.iterate_count
    } else {
        DEFAULT_ITERATE_COUNT
    };
    let delta = CalcOptions::sanitized_delta(opts.iterate_delta).unwrap_or(DEFAULT_ITERATE_DELTA);
    let mode_u16: u16 = match opts.mode {
        CalcMode::Auto => 1,
        CalcMode::Manual => 0,
        CalcMode::AutoNoTable => (-1i16) as u16,
    };
    push_biff_record(out, BIFF8_CALCCOUNT, &count.to_le_bytes());
    push_biff_record(out, BIFF8_CALCMODE, &mode_u16.to_le_bytes());
    push_biff_record(out, BIFF8_ITERATION, &u16::from(opts.iterate).to_le_bytes());
    push_biff_record(out, BIFF8_DELTA, &delta.to_bits().to_le_bytes());
    push_biff_record(
        out,
        BIFF8_SAVERECALC,
        &u16::from(opts.calc_on_save).to_le_bytes(),
    );
}

#[inline]
fn push_biff_record(out: &mut Vec<u8>, opcode: u16, body: &[u8]) {
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&(body.len() as u16).to_le_bytes());
    out.extend_from_slice(body);
}

/// Tracks MS-XLS calculation records across Globals and Worksheet 0 substreams using a field
/// override bitmask (`sheet0` overrides matching `globals` fields).
#[derive(Debug, Default)]
pub(crate) struct Biff8CalcReader {
    globals: CalcOptions,
    sheet0: CalcOptions,
    sheet0_mask: u8,
}

impl Biff8CalcReader {
    fn decode_record(target: &mut CalcOptions, opcode: u16, body: &[u8]) -> u8 {
        match opcode {
            BIFF8_CALCCOUNT => {
                if let Ok(count) = read_u16_le(body, 0) {
                    if CalcOptions::valid_iterate_count(count) {
                        target.iterate_count = count;
                    }
                }
                MASK_CALCCOUNT
            }
            BIFF8_CALCMODE => {
                if let Ok(raw) = read_u16_le(body, 0) {
                    target.mode = match raw as i16 {
                        0 => CalcMode::Manual,
                        -1 => CalcMode::AutoNoTable,
                        _ => CalcMode::Auto,
                    };
                }
                MASK_CALCMODE
            }
            BIFF8_ITERATION => {
                if let Ok(flag) = read_u16_le(body, 0) {
                    target.iterate = flag != 0;
                }
                MASK_ITERATION
            }
            BIFF8_DELTA => {
                if let Ok(bits) = read_u64_le(body, 0) {
                    if let Some(delta) = CalcOptions::sanitized_delta(f64::from_bits(bits)) {
                        target.iterate_delta = delta;
                    }
                }
                MASK_DELTA
            }
            BIFF8_SAVERECALC => {
                if let Ok(flag) = read_u16_le(body, 0) {
                    target.calc_on_save = flag != 0;
                }
                MASK_SAVERECALC
            }
            _ => 0,
        }
    }

    pub(crate) fn global_record(&mut self, opcode: u16, body: &[u8]) {
        let _ = Self::decode_record(&mut self.globals, opcode, body);
    }

    pub(crate) fn sheet0_record(&mut self, opcode: u16, body: &[u8]) {
        self.sheet0_mask |= Self::decode_record(&mut self.sheet0, opcode, body);
    }

    pub(crate) fn finish(self) -> CalcOptions {
        let mut out = self.globals;
        if self.sheet0_mask & MASK_CALCCOUNT != 0 {
            out.iterate_count = self.sheet0.iterate_count;
        }
        if self.sheet0_mask & MASK_CALCMODE != 0 {
            out.mode = self.sheet0.mode;
        }
        if self.sheet0_mask & MASK_ITERATION != 0 {
            out.iterate = self.sheet0.iterate;
        }
        if self.sheet0_mask & MASK_DELTA != 0 {
            out.iterate_delta = self.sheet0.iterate_delta;
        }
        if self.sheet0_mask & MASK_SAVERECALC != 0 {
            out.calc_on_save = self.sheet0.calc_on_save;
        }
        out
    }
}

/// Emits `<table:iteration .../>` inside ODS `<table:calculation-settings>` when non-default.
pub(crate) fn ods_iteration_xml(opts: &CalcOptions) -> String {
    if !opts.has_non_default_iteration() {
        return String::new();
    }
    let status = if opts.iterate { "enable" } else { "disable" };
    let count = if CalcOptions::valid_iterate_count(opts.iterate_count) {
        opts.iterate_count
    } else {
        DEFAULT_ITERATE_COUNT
    };
    let delta = CalcOptions::sanitized_delta(opts.iterate_delta).unwrap_or(DEFAULT_ITERATE_DELTA);
    format!(
        r#"<table:iteration table:status="{status}" table:steps="{count}" table:maximum-difference="{delta}"/>"#
    )
}

/// Reads `<table:iteration>` attributes from ODS `content.xml` into `opts`.
pub(crate) fn read_ods_iteration(content_xml: &str, opts: &mut CalcOptions) {
    let Some((attrs, _)) = extract_tags_or_self_closing_with_attrs(content_xml, "table:iteration")
        .into_iter()
        .next()
    else {
        return;
    };
    if let Some(status) = extract_attr_from_fragment(attrs, "table:status") {
        opts.iterate = status.trim() == "enable";
    }
    if let Some(steps) = extract_attr_from_fragment(attrs, "table:steps")
        .and_then(|s| s.trim().parse::<u16>().ok())
        .filter(|&c| CalcOptions::valid_iterate_count(c))
    {
        opts.iterate_count = steps;
    }
    if let Some(diff) = extract_attr_from_fragment(attrs, "table:maximum-difference")
        .and_then(|s| s.trim().parse::<f64>().ok())
        .and_then(CalcOptions::sanitized_delta)
    {
        opts.iterate_delta = diff;
    }
}

/// Emits `<config:config-item-set config:name="ooo:configuration-settings">` when calculation
/// mode, `calc_on_save`, or `full_calc_on_load` differs from defaults.
pub(crate) fn ods_configuration_settings_xml(opts: &CalcOptions) -> String {
    if !opts.has_non_default_settings() {
        return String::new();
    }
    let auto_calc = opts.mode != CalcMode::Manual;
    let mut xml = format!(
        r#"<config:config-item-set config:name="{OOO_CONFIG_NAME}"><config:config-item config:name="AutoCalculate" config:type="boolean">{auto_calc}</config:config-item>"#
    );
    if opts.mode != CalcMode::Auto {
        let _ = write!(
            xml,
            r#"<config:config-item config:name="EoCalcMode" config:type="string">{}</config:config-item>"#,
            opts.mode.as_str()
        );
    }
    if !opts.calc_on_save {
        xml.push_str(
            r#"<config:config-item config:name="EoCalcOnSave" config:type="boolean">false</config:config-item>"#,
        );
    }
    if opts.full_calc_on_load && opts.mode == CalcMode::Manual {
        xml.push_str(
            r#"<config:config-item config:name="EoFullCalcOnLoad" config:type="boolean">true</config:config-item>"#,
        );
    }
    xml.push_str("</config:config-item-set>");
    xml
}

/// Reads `AutoCalculate` / `EoCalcMode` / `EoCalcOnSave` / `EoFullCalcOnLoad` from `settings.xml`.
pub(crate) fn read_ods_config_settings(settings_xml: &str, opts: &mut CalcOptions) {
    let mut reader = crate::xml_stream::XmlReader::unbounded(settings_xml);
    let mut in_config = false;
    let mut item: Option<String> = None;
    let mut auto_calc: Option<bool> = None;
    let mut eo_mode: Option<CalcMode> = None;
    let mut text_buf = String::new();
    while let Ok(Some(event)) = reader.next_event() {
        match event {
            crate::xml_stream::XmlEvent::Start { name, attrs } => match name {
                "config:config-item-set" => {
                    in_config = attrs.get("config:name").as_deref() == Some(OOO_CONFIG_NAME);
                }
                "config:config-item" if in_config => {
                    item = attrs.get("config:name").map(|s| s.into_owned());
                    text_buf.clear();
                }
                _ => {}
            },
            crate::xml_stream::XmlEvent::Text(text) if in_config && item.is_some() => {
                text_buf.push_str(&text);
            }
            crate::xml_stream::XmlEvent::End("config:config-item") if in_config => {
                if let Some(key) = item.take() {
                    let val = text_buf.trim();
                    match key.as_str() {
                        "AutoCalculate" => {
                            if val == "false" {
                                auto_calc = Some(false);
                            } else if val == "true" {
                                auto_calc = Some(true);
                            }
                        }
                        "EoCalcMode" => eo_mode = CalcMode::parse(val),
                        "EoCalcOnSave" if val == "false" => opts.calc_on_save = false,
                        "EoFullCalcOnLoad" if val == "true" => opts.full_calc_on_load = true,
                        _ => {}
                    }
                }
                text_buf.clear();
            }
            crate::xml_stream::XmlEvent::End("config:config-item-set") => in_config = false,
            _ => {}
        }
    }
    if let Some(mode) = eo_mode {
        opts.mode = mode;
    } else if auto_calc == Some(false) {
        opts.mode = CalcMode::Manual;
    }
    if opts.mode != CalcMode::Manual {
        opts.full_calc_on_load = false;
    }
}
