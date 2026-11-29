//! Locale-specific text and currency conversion functions:
//! - `BAHTTEXT`: Thai Royal Institute currency wording (`0..999,999,999,999,999.99` baht).
//! - `EUROCONVERT`: EC Council Regulation No 2866/98 (+ 1478/2000 & 1086/2006) irrevocable rates
//!   and Article 4 triangulation rounding.
//! - `PHONETIC`: East Asian phonetic ruby guide extraction (`cell_phonetic_coord` fallback to text).

use crate::functions_lookup_text::bounded_text;
use crate::{
    EvalContext, EvaluatedCellValue, Expr, FormulaError, PackedCellCoordinate, SheetEngine,
};

type CellResult = Result<EvaluatedCellValue, FormulaError>;

const THAI_DIGITS: [&str; 10] = [
    "",
    "หนึ่ง",
    "สอง",
    "สาม",
    "สี่",
    "ห้า",
    "หก",
    "เจ็ด",
    "แปด",
    "เก้า",
];
const THAI_PLACES: [&str; 6] = ["", "สิบ", "ร้อย", "พัน", "หมื่น", "แสน"];
const MAX_BAHT_UNITS: u64 = 1_000_000_000_000_000;
const MAX_TRIANGULATION_PRECISION: i64 = 32_767;

#[derive(Clone, Copy)]
struct EuroCurrency {
    code: &'static str,
    rate_per_eur: f64,
    display_decimals: u32,
}

/// Official irrevocable euro conversion rates (1 EUR = rate national currency units) and
/// currency subunit precision under EC Reg 2866/98, 1478/2000, and 1086/2006.
const EURO_CURRENCIES: [EuroCurrency; 14] = [
    EuroCurrency {
        code: "EUR",
        rate_per_eur: 1.0,
        display_decimals: 2,
    },
    EuroCurrency {
        code: "ATS",
        rate_per_eur: 13.7603,
        display_decimals: 2,
    },
    EuroCurrency {
        code: "BEF",
        rate_per_eur: 40.3399,
        display_decimals: 0,
    },
    EuroCurrency {
        code: "DEM",
        rate_per_eur: 1.95583,
        display_decimals: 2,
    },
    EuroCurrency {
        code: "ESP",
        rate_per_eur: 166.386,
        display_decimals: 0,
    },
    EuroCurrency {
        code: "FIM",
        rate_per_eur: 5.94573,
        display_decimals: 2,
    },
    EuroCurrency {
        code: "FRF",
        rate_per_eur: 6.55957,
        display_decimals: 2,
    },
    EuroCurrency {
        code: "GRD",
        rate_per_eur: 340.75,
        display_decimals: 0,
    },
    EuroCurrency {
        code: "IEP",
        rate_per_eur: 0.787564,
        display_decimals: 2,
    },
    EuroCurrency {
        code: "ITL",
        rate_per_eur: 1936.27,
        display_decimals: 0,
    },
    EuroCurrency {
        code: "LUF",
        rate_per_eur: 40.3399,
        display_decimals: 0,
    },
    EuroCurrency {
        code: "NLG",
        rate_per_eur: 2.20371,
        display_decimals: 2,
    },
    EuroCurrency {
        code: "PTE",
        rate_per_eur: 200.482,
        display_decimals: 0,
    },
    EuroCurrency {
        code: "SIT",
        rate_per_eur: 239.64,
        display_decimals: 2,
    },
];

fn lookup_euro_currency(code: &str) -> Option<EuroCurrency> {
    EURO_CURRENCIES
        .iter()
        .copied()
        .find(|entry| entry.code.eq_ignore_ascii_case(code))
}

#[inline]
fn round_places(val: f64, places: u32) -> f64 {
    if places == 0 {
        return val.round();
    }
    if places > 15 {
        return val;
    }
    let scale = 10f64.powi(places as i32);
    let scaled = val * scale;
    if scaled.is_finite() {
        scaled.round() / scale
    } else {
        val
    }
}

/// Formats one non-zero 6-digit block (`1..=999_999`) according to Thai Royal Institute rules.
fn push_thai_six_digit_block(block: u32, out: &mut String) {
    let mut digits = [0u8; 6];
    let mut rem = block;
    for slot in &mut digits {
        *slot = (rem % 10) as u8;
        rem /= 10;
    }
    let mut has_higher = false;
    for pos in (0..6usize).rev() {
        let d = digits[pos];
        if d == 0 {
            continue;
        }
        match pos {
            1 => match d {
                1 => out.push_str("สิบ"),
                2 => out.push_str("ยี่สิบ"),
                _ => {
                    out.push_str(THAI_DIGITS[usize::from(d)]);
                    out.push_str("สิบ");
                }
            },
            0 => {
                if d == 1 && has_higher {
                    out.push_str("เอ็ด");
                } else {
                    out.push_str(THAI_DIGITS[usize::from(d)]);
                }
            }
            _ => {
                out.push_str(THAI_DIGITS[usize::from(d)]);
                out.push_str(THAI_PLACES[pos]);
            }
        }
        has_higher = true;
    }
}

fn push_thai_integer(mut value: u64, out: &mut String) {
    if value == 0 {
        out.push_str("ศูนย์");
        return;
    }
    let mut blocks = [0u32; 3];
    let mut count = 0usize;
    while value > 0 {
        blocks[count] = (value % 1_000_000) as u32;
        value /= 1_000_000;
        count += 1;
    }
    for idx in (0..count).rev() {
        let block = blocks[idx];
        if block > 0 {
            push_thai_six_digit_block(block, out);
        }
        if idx > 0 {
            out.push_str("ล้าน");
        }
    }
}

fn format_baht_text(raw: f64) -> Result<String, FormulaError> {
    if !raw.is_finite() || raw.abs() >= MAX_BAHT_UNITS as f64 {
        return Err(FormulaError::Value);
    }
    let negative = raw < 0.0;
    let total_satang_f = (raw.abs() * 100.0).round();
    if !total_satang_f.is_finite() || total_satang_f >= (MAX_BAHT_UNITS as f64) * 100.0 {
        return Err(FormulaError::Value);
    }
    let total_satang = total_satang_f as u64;
    if total_satang == 0 {
        return Ok("ศูนย์บาทถ้วน".to_string());
    }
    let baht = total_satang / 100;
    let satang = (total_satang % 100) as u32;
    if baht >= MAX_BAHT_UNITS {
        return Err(FormulaError::Value);
    }

    let mut out = String::with_capacity(96);
    if negative {
        out.push_str("ลบ");
    }
    if baht > 0 {
        push_thai_integer(baht, &mut out);
        out.push_str("บาท");
    }
    if satang == 0 {
        out.push_str("ถ้วน");
    } else {
        push_thai_six_digit_block(satang, &mut out);
        out.push_str("สตางค์");
    }
    Ok(out)
}

impl SheetEngine {
    pub(crate) fn fn_bahttext(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        if args.len() != 1 {
            return Err(FormulaError::Value);
        }
        let n = match self.eval_arg_val(&args[0], ctx, depth)? {
            EvaluatedCellValue::Empty => 0.0,
            other => other.as_number().ok_or(FormulaError::Value)?,
        };
        let out = format_baht_text(n)?;
        bounded_text(out)
    }

    pub(crate) fn fn_euroconvert(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        if !(3..=5).contains(&args.len()) {
            return Err(FormulaError::Value);
        }
        let amount = self
            .eval_arg_val(&args[0], ctx, depth)?
            .as_number()
            .ok_or(FormulaError::Value)?;
        if !amount.is_finite() {
            return Err(FormulaError::Num);
        }

        let source_code = match self.eval_arg_val(&args[1], ctx, depth)? {
            EvaluatedCellValue::Text(s) => s,
            _ => return Err(FormulaError::Value),
        };
        let target_code = match self.eval_arg_val(&args[2], ctx, depth)? {
            EvaluatedCellValue::Text(s) => s,
            _ => return Err(FormulaError::Value),
        };
        let source = lookup_euro_currency(&source_code).ok_or(FormulaError::Value)?;
        let target = lookup_euro_currency(&target_code).ok_or(FormulaError::Value)?;

        let full_precision = match args.get(3) {
            None => false,
            Some(arg) if matches!(arg.peeled(), Expr::Missing) => false,
            Some(arg) => match self.eval_arg_val(arg, ctx, depth)? {
                EvaluatedCellValue::Empty => false,
                EvaluatedCellValue::Boolean(b) => b,
                EvaluatedCellValue::Number(n) => n != 0.0,
                _ => return Err(FormulaError::Value),
            },
        };

        let tri_precision: Option<u32> = match args.get(4) {
            None => None,
            Some(arg) if matches!(arg.peeled(), Expr::Missing) => None,
            Some(arg) => {
                let raw = match self.eval_arg_val(arg, ctx, depth)? {
                    EvaluatedCellValue::Empty => 0.0,
                    other => other.as_number().ok_or(FormulaError::Value)?,
                };
                if !raw.is_finite() {
                    return Err(FormulaError::Num);
                }
                let t = raw.round_ties_even();
                if t < 3.0 {
                    return Err(FormulaError::Value);
                }
                if t > MAX_TRIANGULATION_PRECISION as f64 {
                    return Err(FormulaError::Num);
                }
                Some(t as u32)
            }
        };

        if source.code == target.code {
            return Ok(EvaluatedCellValue::Number(amount));
        }

        let eur = if source.code == "EUR" {
            amount
        } else {
            let base = amount / source.rate_per_eur;
            match tri_precision {
                Some(p) => round_places(base, p),
                None => base,
            }
        };
        if !eur.is_finite() {
            return Err(FormulaError::Num);
        }

        let converted = if target.code == "EUR" {
            eur
        } else {
            let scaled = eur * target.rate_per_eur;
            if !scaled.is_finite() {
                return Err(FormulaError::Num);
            }
            scaled
        };

        let final_value = if full_precision {
            converted
        } else {
            round_places(converted, target.display_decimals)
        };
        if !final_value.is_finite() {
            return Err(FormulaError::Num);
        }
        Ok(EvaluatedCellValue::Number(final_value))
    }

    pub(crate) fn fn_phonetic(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> CellResult {
        if args.len() != 1 {
            return Err(FormulaError::Value);
        }
        let ep = args[0].peeled();
        if let Expr::ErrorLiteral(e) = ep {
            return Err(*e);
        }
        let (sheet_opt, range) = if let Expr::SpillRef(sp) = ep {
            self.spill_ref_range(sp.sheet.as_deref(), sp.coord, ctx, depth + 1)?
        } else {
            match self.extract_range_and_sheet_ctx(ep, ctx, depth + 1)? {
                Some((s, r, false)) if !Self::is_virtual_sheet(s.as_deref()) => (s, r),
                _ => {
                    return match self.eval_arg_val(ep, ctx, depth)? {
                        EvaluatedCellValue::Text(s) => bounded_text(s),
                        _ => Err(FormulaError::Value),
                    };
                }
            }
        };

        let coord = PackedCellCoordinate::new(
            range.start.row().min(range.end.row()),
            range.start.col().min(range.end.col()),
        )
        .map_err(|_| FormulaError::Ref)?;
        let target = self
            .resolve_sheet_ref(sheet_opt.as_deref(), ctx)
            .ok_or(FormulaError::Ref)?;

        if let Some(ruby) = target.cell_phonetic_coord(coord) {
            return bounded_text(ruby.to_string());
        }

        match self.eval_sheet_coord(sheet_opt.as_deref(), coord, ctx, depth) {
            EvaluatedCellValue::Empty => Ok(EvaluatedCellValue::Text(String::new())),
            EvaluatedCellValue::Error(e) => Err(e),
            other => bounded_text(other.to_display_string()),
        }
    }
}
