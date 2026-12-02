//! Property-based convergence and insertion-order invariance verification across 1,000 random
//! dynamic-array spreadsheets (`SEQUENCE`, `SORT`, `#` spill ranges, and range aggregations).
//!
//! For any sheet free of history-dependent `#SPILL!` collisions or `#NUM!` errors, full recalc,
//! repeated recalc (fixed point), shuffled cell insertion order, and incremental per-edit recalc
//! must converge to identical visible sheet state.
#![allow(clippy::unwrap_used, reason = "integration tests assert via unwrap")]

mod dynamic_support;
use dynamic_support::{new_empty_model, Model};

const GRID_ROWS: u64 = 5;
const GRID_COLS: u64 = 5;
const POPULATED_CELLS: usize = 12;
const TRIALS: u64 = 1000;

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn bound(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
}

fn a1(row: u64, col: u64) -> String {
    format!("{}{}", (b'A' + (col - 1) as u8) as char, row)
}

fn pick_cell(rng: &mut SplitMix64) -> String {
    a1(1 + rng.bound(GRID_ROWS), 1 + rng.bound(GRID_COLS))
}

fn synth_formula(rng: &mut SplitMix64) -> String {
    match rng.bound(15) {
        0 | 1 => format!("{}", 1 + rng.bound(4)),
        2 => format!("={}+1", pick_cell(rng)),
        3 => format!("={}*2", pick_cell(rng)),
        4 => format!("=SUM({}:{})", pick_cell(rng), pick_cell(rng)),
        5 => {
            let (r, c) = (1 + rng.bound(GRID_ROWS), 1 + rng.bound(GRID_COLS));
            format!("={}:{}", a1(r, c), a1(r + 2, c))
        }
        6 => format!("=SEQUENCE({})", 1 + rng.bound(3)),
        7 => format!("=SEQUENCE({})", pick_cell(rng)),
        8 => format!("={}#", pick_cell(rng)),
        9 => format!("=SUM({}#)", pick_cell(rng)),
        10 => format!("=SORT({}:{})", pick_cell(rng), pick_cell(rng)),
        11 => format!("={}+{}", pick_cell(rng), pick_cell(rng)),
        12 => format!("=SEQUENCE({}+{})", pick_cell(rng), pick_cell(rng)),
        _ => format!(
            "=SUM({}:{})+{}",
            pick_cell(rng),
            pick_cell(rng),
            pick_cell(rng)
        ),
    }
}

fn generate_sheet(seed: u64) -> Vec<(String, String)> {
    let mut rng = SplitMix64(seed ^ 0xA24B_AED4_963E_E407);
    let mut out: Vec<(String, String)> = Vec::new();
    while out.len() < POPULATED_CELLS {
        let coord = pick_cell(&mut rng);
        if out.iter().all(|(c, _)| c != &coord) {
            out.push((coord, synth_formula(&mut rng)));
        }
    }
    out
}

fn permute(items: &[(String, String)], seed: u64) -> Vec<(String, String)> {
    let mut rng = SplitMix64(seed.wrapping_mul(0x517C_C1B7_2722_0A95));
    let mut out = items.to_vec();
    for i in (1..out.len()).rev() {
        out.swap(i, rng.bound((i + 1) as u64) as usize);
    }
    out
}

fn capture_grid(model: &Model) -> Vec<String> {
    let mut rows = Vec::new();
    for r in 1..=GRID_ROWS + 6 {
        for c in 1..=GRID_COLS + 6 {
            let coord = a1(r, c);
            let txt = model._get_text(&coord);
            if !txt.is_empty() {
                rows.push(format!("{coord}:{txt}"));
            }
        }
    }
    rows
}

#[test]
fn random_dynamic_sheets_converge_to_order_independent_fixed_point() {
    for seed in 1..=TRIALS {
        let entries = generate_sheet(seed);

        let mut batch = new_empty_model();
        for (coord, raw) in &entries {
            batch._set(coord, raw);
        }
        batch.evaluate();
        let snap1 = capture_grid(&batch);
        batch.evaluate();
        let snap2 = capture_grid(&batch);
        let settled = batch.last.as_ref().unwrap().changed.is_empty();

        let mut reordered = new_empty_model();
        for (coord, raw) in &permute(&entries, seed) {
            reordered._set(coord, raw);
        }
        reordered.evaluate();
        let snap_perm = capture_grid(&reordered);

        let mut incremental = new_empty_model();
        for (coord, raw) in &entries {
            incremental._set(coord, raw);
            incremental.evaluate();
        }
        let snap_inc = capture_grid(&incremental);

        let has_history_error = snap1
            .iter()
            .chain(&snap2)
            .chain(&snap_perm)
            .chain(&snap_inc)
            .any(|line| line.ends_with("#SPILL!") || line.ends_with("#NUM!"));
        if !has_history_error {
            assert!(settled, "seed {seed} did not reach fixed point");
            assert_eq!(snap1, snap2, "seed {seed} second evaluation drifted");
            assert_eq!(snap1, snap_perm, "seed {seed} permutation differed");
            assert_eq!(snap1, snap_inc, "seed {seed} incremental eval differed");
        }
    }
}
