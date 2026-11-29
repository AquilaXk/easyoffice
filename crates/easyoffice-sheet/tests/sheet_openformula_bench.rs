//! Lightweight formula throughput benchmark harness (ignored during normal CI).

use easyoffice_sheet::{EvaluatedCellValue, SheetEngine};
use std::hint::black_box;
use std::time::Instant;

#[test]
#[ignore = "measurement harness"]
fn benchmark_matrix_regression_bessel_and_textsplit() {
    let mut eng = SheetEngine::new("Bench");
    for r in 1..=256 {
        eng.set_cell(&format!("A{r}"), format!("{r}")).unwrap();
        eng.set_cell(&format!("B{r}"), format!("{}", (r as f64) * 1.5 + 3.0))
            .unwrap();
    }
    let start = Instant::now();
    for _ in 0..50 {
        let res = eng.evaluate_formula_str("=INDEX(LINEST(B1:B256,A1:A256,TRUE,TRUE),1,1)");
        assert!(matches!(res, EvaluatedCellValue::Number(_)));
        black_box(&res);
    }
    let qr_elapsed = start.elapsed();

    let start2 = Instant::now();
    for i in 1..=500 {
        let x = f64::from(i) * 0.05;
        let res =
            eng.evaluate_formula_str(&format!("=BESSELJ({x},5)+BESSELY({x},5)+BESSELK({x},3)"));
        assert!(matches!(res, EvaluatedCellValue::Number(_)));
        black_box(&res);
    }
    let bessel_elapsed = start2.elapsed();

    let start3 = Instant::now();
    for _ in 0..200 {
        let res = eng.evaluate_formula_str("=SUMSQ(MMULT(MUNIT(24),MINVERSE(MUNIT(24))))");
        assert!(matches!(res, EvaluatedCellValue::Number(_)));
        black_box(&res);
    }
    let lu_elapsed = start3.elapsed();

    println!("qr={qr_elapsed:?} bessel={bessel_elapsed:?} lu={lu_elapsed:?}");
}
