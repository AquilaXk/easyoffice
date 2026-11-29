//! Physical unit conversion evaluator per OASIS OpenFormula 1.3 §6.16.17, BIPM SI
//! decimal/binary prefixes, NIST SP 811, and ISO 80000 (`CONVERT`).
//!
//! Builds a static hash index once across all canonical units and alternate symbols, resolves
//! binary (`ki`..`Yi`) and decimal (`y`..`Y`, `da`) prefixes in O(1), enforces dimensional
//! compatibility (`#N/A` on category mismatch or unknown symbol), and checks finite output.

use crate::functions_fin_args::ArgRule;
use crate::{EvalContext, EvaluatedCellValue, Expr, FormulaError, SheetEngine};
use std::collections::HashMap;
use std::sync::OnceLock;

/// `(symbol, alternate symbols, physical quantity, scale factor to SI base unit)`.
type Unit = (&'static str, &'static [&'static str], &'static str, f64);

const UNITS: &[Unit] = &[
    ("Eh", &[], "energy", 4.3597447222071e-18),
    ("admkn", &[], "speed", 0.5147733333333333),
    ("A", &[], "electric_current", 1.0),
    ("A/m", &[], "magnetic_field_intensity", 1.0),
    ("Å", &["ang"], "length", 1e-10),
    ("ar", &[], "area", 100.0),
    ("ua", &["au"], "length", 1.495978707e11),
    ("atm", &["at"], "pressure", 101325.0),
    ("bar", &[], "pressure", 100000.0),
    ("psi", &[], "pressure", 6894.757293168361),
    ("Torr", &[], "pressure", 101325.0 / 760.0),
    ("Bq", &[], "radioactivity", 1.0),
    ("bit", &["b"], "information", 1.0),
    ("BTU", &["btu"], "energy", 1055.05585262),
    ("byte", &[], "information", 8.0),
    ("cd", &[], "luminous_intensity", 1.0),
    ("C", &["cel"], "temperature", 1.0),
    ("ang3", &["ang^3"], "volume", 1e-30),
    ("ft3", &["ft^3"], "volume", 0.028316846592),
    ("in3", &["in^3"], "volume", 0.000016387064),
    ("ly3", &["ly^3"], "volume", 8.46786664623715e47),
    ("m3", &["m^3"], "volume", 1.0),
    ("mi3", &["mi^3"], "volume", 4168181825.44058),
    ("Nmi3", &["Nmi^3"], "volume", 6352182208.0),
    (
        "Pica3",
        &["Picapt3", "Pica^3", "Picapt^3"],
        "volume",
        7.58660370370369e-8,
    ),
    ("yd3", &["yd^3"], "volume", 0.764554857984),
    ("cup", &[], "volume", 0.0002365882365),
    ("Da", &["u"], "mass", 1.6605390666e-27),
    ("d", &["day"], "time", 86400.0),
    ("°", &[], "angle", 0.017453292519943295),
    ("dyn", &["dy"], "force", 1e-5),
    ("eV", &["ev"], "energy", 1.602176634e-19),
    ("ell", &[], "length", 1.143),
    ("erg", &["e"], "energy", 1e-7),
    ("F", &["fah"], "temperature", 1.0),
    ("oz", &[], "volume", 0.0000295735295625),
    ("ft", &[], "length", 0.3048),
    ("flb", &[], "energy", 1.3558179483314),
    ("Gal", &[], "acceleration", 0.01),
    ("gal", &[], "volume", 0.003785411784),
    ("G", &["ga"], "magnetic_flux_density", 1e-4),
    ("grain", &[], "mass", 0.00006479891),
    ("g", &[], "mass", 0.001),
    ("Gy", &[], "absorbed_dose", 1.0),
    ("GRT", &["regton"], "volume", 2.8316846592),
    ("ha", &[], "area", 10000.0),
    ("H", &[], "inductance", 1.0),
    ("Hz", &[], "frequency", 1.0),
    ("HP", &[], "power", 745.6998715822702),
    ("HPh", &["hh", "hph"], "energy", 2684519.5376961727),
    ("h", &["hr"], "time", 3600.0),
    ("uk_gal", &[], "volume", 0.00454609),
    ("lcwt", &["uk_cwt", "hweight"], "mass", 50.80234544),
    ("uk_qt", &[], "volume", 0.0011365225),
    ("brton", &["uk_ton", "LTON"], "mass", 1016.0469088),
    ("in", &[], "length", 0.0254),
    ("uk_acre", &[], "area", 4046.8564224),
    ("cal", &[], "energy", 4.1868),
    ("J", &[], "energy", 1.0),
    ("kat", &[], "catalytic_activity", 1.0),
    ("K", &["kel"], "temperature", 1.0),
    ("kg", &[], "mass", 1.0),
    ("kn", &[], "speed", 0.5144444444444445),
    ("ly", &[], "length", 9460730472580800.0),
    ("L", &["l", "lt"], "volume", 0.001),
    ("lm", &[], "luminous_flux", 1.0),
    ("lx", &[], "illuminance", 1.0),
    ("Mx", &[], "magnetic_flux", 1e-8),
    ("MTON", &[], "volume", 1.13267386368),
    ("m/h", &["m/hr"], "speed", 1.0 / 3600.0),
    ("m/s", &["m/sec"], "speed", 1.0),
    ("pc", &["parsec"], "length", 30856775814913673.0),
    ("m", &[], "length", 1.0),
    ("mph", &[], "speed", 0.44704),
    ("mmHg", &[], "pressure", 133.322387415),
    ("min", &["mn"], "time", 60.0),
    ("tspm", &[], "volume", 5e-6),
    ("mol", &[], "amount_of_substance", 1.0),
    ("Morgen", &[], "area", 2500.0),
    ("M", &["Nmi"], "length", 1852.0),
    ("N", &[], "force", 1.0),
    ("Oe", &[], "magnetic_field_intensity", 79.57747154594767),
    ("Ω", &["ohm"], "electric_resistance", 1.0),
    ("ozm", &[], "mass", 0.028349523125),
    ("Pa", &[], "pressure", 1.0),
    ("PS", &[], "power", 735.49875),
    ("ph", &[], "illuminance", 1e-4),
    ("pica", &[], "length", 0.0003527777777777778),
    ("Pica", &["Picapt"], "length", 0.004233333333333333),
    ("P", &[], "dynamic_viscosity", 0.1),
    ("pond", &[], "force", 0.00980665),
    ("lbf", &[], "force", 4.4482216152605),
    ("lbm", &[], "mass", 0.45359237),
    ("qt", &[], "volume", 0.000946352946),
    ("rad", &[], "angle", 1.0),
    ("Rank", &[], "temperature", 1.0),
    ("Reau", &[], "temperature", 1.0),
    ("s", &["sec"], "time", 1.0),
    ("cwt", &["shweight"], "mass", 45.359237),
    ("S", &[], "electrical_conductance", 1.0),
    ("Sv", &[], "equivalent_dose", 1.0),
    ("sg", &[], "mass", 14.593902937206364),
    ("ang2", &["ang^2"], "area", 1e-20),
    ("ft2", &["ft^2"], "area", 0.09290304),
    ("in2", &["in^2"], "area", 0.00064516),
    ("ly2", &["ly^2"], "area", 8.950542107481893e31),
    ("m2", &["m^2"], "area", 1.0),
    ("mi2", &["mi^2"], "area", 2589988.110336),
    ("Nmi2", &["Nmi^2"], "area", 3429904.0),
    (
        "Pica2",
        &["Picapt2", "Pica^2", "Picapt^2"],
        "area",
        0.00001792111111111111,
    ),
    ("yd2", &["yd^2"], "area", 0.83612736),
    ("mi", &[], "length", 1609.344),
    ("sr", &[], "solid_angle", 1.0),
    ("sb", &[], "luminance", 1e4),
    ("St", &[], "kinematic_viscosity", 1e-4),
    ("stone", &[], "mass", 6.35029318),
    ("tbs", &[], "volume", 0.00001478676478125),
    ("tsp", &[], "volume", 0.00000492892159375),
    ("T", &[], "magnetic_flux_density", 1.0),
    ("c", &[], "energy", 4.184),
    ("ton", &[], "mass", 907.18474),
    ("t", &[], "mass", 1000.0),
    ("uk_pt", &[], "volume", 0.00056826125),
    ("bushel", &[], "volume", 0.03523907016688),
    ("barrel", &[], "volume", 0.158987294928),
    ("pt", &["us_pt"], "volume", 0.000473176473),
    ("survey_mi", &[], "length", 1609.3472186944373),
    ("us_acre", &[], "area", 4046.872609874252),
    ("V", &[], "voltage", 1.0),
    ("W", &[], "power", 1.0),
    ("Wh", &["wh"], "energy", 3600.0),
    ("Wb", &[], "magnetic_flux", 1.0),
    ("yd", &[], "length", 0.9144),
    ("yr", &[], "time", 31557600.0),
];

/// O(1) prefix recognizer matching BIPM binary (`ki`..`Yi`), `da`, and 1-letter SI decimal prefixes.
#[inline]
fn split_prefix(symbol: &str) -> Option<(usize, f64, bool)> {
    let bytes = symbol.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b'i' {
        let mul = match bytes[0] {
            b'k' => 1_024.0,
            b'M' => 1_048_576.0,
            b'G' => 1_073_741_824.0,
            b'T' => 1_099_511_627_776.0,
            b'P' => 1_125_899_906_842_624.0,
            b'E' => 1_152_921_504_606_846_976.0,
            b'Z' => 1_180_591_620_717_411_303_424.0,
            b'Y' => 1_208_925_819_614_629_174_706_176.0,
            _ => return None,
        };
        return Some((2, mul, true));
    }
    if bytes.starts_with(b"da") {
        return Some((2, 1e1, false));
    }
    let mul = match *bytes.first()? {
        b'Y' => 1e24,
        b'Z' => 1e21,
        b'E' => 1e18,
        b'P' => 1e15,
        b'T' => 1e12,
        b'G' => 1e9,
        b'M' => 1e6,
        b'k' => 1e3,
        b'h' => 1e2,
        b'e' => 1e1,
        b'd' => 1e-1,
        b'c' => 1e-2,
        b'm' => 1e-3,
        b'u' => 1e-6,
        b'n' => 1e-9,
        b'p' => 1e-12,
        b'f' => 1e-15,
        b'a' => 1e-18,
        b'z' => 1e-21,
        b'y' => 1e-24,
        _ => return None,
    };
    Some((1, mul, false))
}

fn unit_index() -> &'static HashMap<&'static str, usize> {
    static INDEX: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut map = HashMap::with_capacity(UNITS.len() * 2);
        for (row, (symbol, alternates, _, _)) in UNITS.iter().enumerate() {
            let prev = map.insert(*symbol, row);
            debug_assert!(prev.is_none(), "duplicate unit symbol: {symbol}");
            for alternate in *alternates {
                let prev_alt = map.insert(*alternate, row);
                debug_assert!(prev_alt.is_none(), "duplicate unit alias: {alternate}");
            }
        }
        map
    })
}

fn lookup(symbol: &str) -> Option<(&'static Unit, f64)> {
    let index = unit_index();
    if let Some(&row) = index.get(symbol) {
        return Some((&UNITS[row], 1.0));
    }
    let (prefix_len, multiplier, binary) = split_prefix(symbol)?;
    let unit = &UNITS[*index.get(&symbol[prefix_len..])?];
    if binary && unit.2 != "information" {
        return None;
    }
    // Offset temperature scales (`C`, `F`, `Rank`, `Reau`) and pre-prefixed `kg` reject SI prefixes.
    if unit.0 == "kg" || (unit.2 == "temperature" && unit.0 != "K") {
        return None;
    }
    Some((unit, multiplier))
}

fn temperature(value: f64, from: &str, from_mul: f64, to: &str, to_mul: f64) -> f64 {
    let kelvin = match from {
        "C" => value + 273.15,
        "F" => (value - 32.0) * 5.0 / 9.0 + 273.15,
        "K" => value * from_mul,
        "Rank" => value * 5.0 / 9.0,
        "Reau" => value * 5.0 / 4.0 + 273.15,
        _ => return value,
    };
    match to {
        "C" => kelvin - 273.15,
        "F" => (kelvin - 273.15) * 9.0 / 5.0 + 32.0,
        "K" => kelvin / to_mul,
        "Rank" => kelvin * 9.0 / 5.0,
        "Reau" => (kelvin - 273.15) * 4.0 / 5.0,
        _ => value,
    }
}

impl SheetEngine {
    pub(crate) fn eval_convert(
        &self,
        args: &[Expr],
        ctx: &mut EvalContext<'_>,
        depth: usize,
    ) -> Result<EvaluatedCellValue, FormulaError> {
        let a = self.fin_args(args, (3, 3), ArgRule::Strict, ctx, depth)?;
        let value = a.num(0)?;
        let (from, to) = (a.text(1), a.text(2));
        let (Some((from_unit, from_multiplier)), Some((to_unit, to_multiplier))) =
            (lookup(&from), lookup(&to))
        else {
            return Err(FormulaError::Na);
        };
        if from_unit.2 != to_unit.2 {
            return Err(FormulaError::Na);
        }
        let result = if from_unit.2 == "temperature" {
            temperature(
                value,
                from_unit.0,
                from_multiplier,
                to_unit.0,
                to_multiplier,
            )
        } else {
            value * from_unit.3 * from_multiplier / (to_unit.3 * to_multiplier)
        };
        if !result.is_finite() {
            return Err(FormulaError::Num);
        }
        Ok(EvaluatedCellValue::Number(result))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_symbols_are_unique_and_prefix_rules_hold() {
        let mut seen = HashMap::new();
        for (i, (sym, alts, _, _)) in UNITS.iter().enumerate() {
            assert!(seen.insert(*sym, i).is_none(), "duplicate symbol {sym}");
            for alt in *alts {
                assert!(seen.insert(*alt, i).is_none(), "duplicate alias {alt}");
            }
        }
        assert!(lookup("kC").is_none());
        assert!(lookup("kkg").is_none());
        assert!(lookup("kim").is_none());
        let (u_e, _) = lookup("e").unwrap();
        assert_eq!(u_e.2, "energy");
        let (u_b, _) = lookup("b").unwrap();
        assert_eq!(u_b.2, "information");
        let k_to_c = temperature(273_150.0, "K", 1e-3, "C", 1.0);
        assert!((k_to_c - 0.0).abs() < 1e-12);
    }
}
