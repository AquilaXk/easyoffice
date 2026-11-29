use super::{assert_bool, assert_err, assert_num, assert_rel, eval};
use easyoffice_sheet::{EvaluatedCellValue, FormulaError, SheetEngine};

#[test]
fn tvm_identities_and_amortization() {
    let mut eng = SheetEngine::new("S");
    // Discrete compounding: PV + PMT*annuity + FV*discount = 0
    assert_rel(
        &mut eng,
        "=PV(0.05,10,0,-1000)",
        1000.0 / 1.05_f64.powi(10),
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=FV(0.05,10,0,-1000)",
        1000.0 * 1.05_f64.powi(10),
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=FV(0.06/12,120,PMT(0.06/12,120,100000),100000)",
        0.0,
        1e-9,
    );
    assert_rel(
        &mut eng,
        "=RATE(120,PMT(0.06/12,120,100000),100000)",
        0.06 / 12.0,
        1e-9,
    );
    assert_rel(
        &mut eng,
        "=NPER(0.06/12,PMT(0.06/12,120,100000),100000)",
        120.0,
        1e-9,
    );
    // Single-period IPMT + PPMT = PMT
    assert_rel(
        &mut eng,
        "=IPMT(0.05/12,17,60,12000)+PPMT(0.05/12,17,60,12000)-PMT(0.05/12,60,12000)",
        0.0,
        1e-11,
    );
    assert_rel(
        &mut eng,
        "=CUMIPMT(0.08/12,360,200000,1,360,0)+CUMPRINC(0.08/12,360,200000,1,360,0)-360*PMT(0.08/12,360,200000)",
        0.0,
        1e-8,
    );
    assert_rel(&mut eng, "=ISPMT(0.10,1,4,40000)", -3000.0, 1e-12);
    assert_rel(
        &mut eng,
        "=FVSCHEDULE(1000,HSTACK(0.05,0.1,0.02))",
        1000.0 * 1.05 * 1.1 * 1.02,
        1e-12,
    );
    assert_rel(&mut eng, "=NOMINAL(EFFECT(0.12,12),12)", 0.12, 1e-12);
    assert_rel(
        &mut eng,
        "=PDURATION(0.05,1000,2000)",
        2.0_f64.ln() / 1.05_f64.ln(),
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=RRI(10,1000,2000)",
        2.0_f64.powf(0.1) - 1.0,
        1e-12,
    );
    assert_rel(&mut eng, "=DOLLARFR(DOLLARDE(1.0625,16),16)", 1.0625, 1e-12);
}

#[test]
fn cashflows_and_depreciation_identities() {
    let mut eng = SheetEngine::new("S");
    // Cash flows in A1:A4 -> IRR satisfies NPV(irr, cf) == 0
    for (r, v) in [(1, "-1000"), (2, "300"), (3, "450"), (4, "500")] {
        eng.set_cell(&format!("A{r}"), v).unwrap();
    }
    assert_rel(&mut eng, "=NPV(IRR(A1:A4),A2:A4)+A1", 0.0, 1e-9);
    // MIRR: FV_pos(0.1) = 300*1.21 + 450*1.1 + 500 = 1358; |PV_neg| = 1000 -> (1.358)^(1/3) - 1
    assert_rel(
        &mut eng,
        "=MIRR(A1:A4,0.08,0.1)",
        (1358.0_f64 / 1000.0).powf(1.0 / 3.0) - 1.0,
        1e-12,
    );

    // XIRR / XNPV consistency
    for (r, d) in [
        (1, "=DATE(2024,1,1)"),
        (2, "=DATE(2024,7,1)"),
        (3, "=DATE(2025,1,1)"),
    ] {
        eng.set_cell(&format!("B{r}"), d).unwrap();
    }
    for (r, v) in [(1, "-1000"), (2, "500"), (3, "600")] {
        eng.set_cell(&format!("C{r}"), v).unwrap();
    }
    assert_rel(&mut eng, "=XNPV(XIRR(C1:C3,B1:B3),C1:C3,B1:B3)", 0.0, 1e-8);

    // Depreciation total equals (cost - salvage)
    assert_num(&mut eng, "=SLN(10000,1000,9)", 1000.0, 1e-12);
    assert_rel(
        &mut eng,
        "=SUM(SYD(10000,1000,4,1),SYD(10000,1000,4,2),SYD(10000,1000,4,3),SYD(10000,1000,4,4))",
        9000.0,
        1e-12,
    );
    assert_rel(&mut eng, "=VDB(10000,1000,5,0,5)", 9000.0, 1e-9);
    assert_rel(&mut eng, "=DB(10000,1000,5,1)", 3690.0, 1e-9);
    assert_rel(&mut eng, "=DDB(10000,1000,5,1)", 4000.0, 1e-12);
    assert_rel(
        &mut eng,
        "=AMORLINC(2400,DATE(2024,1,1),DATE(2024,12,31),300,1,0.15,1)",
        360.0,
        1e-2,
    );
    // 1/0.15 = 6.67y -> coeff 2.5 -> rate 0.375; p0 = 900, p1 = round(1500 * 0.375) = 563
    assert_num(
        &mut eng,
        "=AMORDEGRC(2400,DATE(2024,1,1),DATE(2024,12,31),300,1,0.15,1)",
        563.0,
        0.0,
    );
}

#[test]
fn securities_coupons_and_price_yield_roundtrips() {
    let mut eng = SheetEngine::new("S");
    let settle = "DATE(2024,4,15)";
    let mature = "DATE(2029,11,15)";
    // Coupon partitions: COUPDAYBS + COUPDAYSNC == COUPDAYS for actual/actual or 30/360
    assert_rel(
        &mut eng,
        &format!("=COUPDAYBS({settle},{mature},2,0)+COUPDAYSNC({settle},{mature},2,0)-COUPDAYS({settle},{mature},2,0)"),
        0.0,
        1e-12,
    );
    assert_num(
        &mut eng,
        &format!("=COUPNUM({settle},{mature},2,0)"),
        12.0,
        1e-12,
    );
    assert_bool(
        &mut eng,
        &format!("=COUPPCD({settle},{mature},2,0)<={settle}"),
        true,
    );
    assert_bool(
        &mut eng,
        &format!("=COUPNCD({settle},{mature},2,0)>={settle}"),
        true,
    );

    // Bond PRICE <-> YIELD exact inverse for semi-annual coupon bond
    assert_rel(
        &mut eng,
        &format!(
            "=YIELD({settle},{mature},0.055,PRICE({settle},{mature},0.055,0.062,100,2,0),100,2,0)"
        ),
        0.062,
        1e-8,
    );
    // Par bond: when coupon == yield on coupon date, clean price == redemption
    assert_rel(
        &mut eng,
        "=PRICE(DATE(2024,5,15),DATE(2029,5,15),0.06,0.06,100,2,0)",
        100.0,
        1e-11,
    );
    // Macaulay DURATION & MDURATION relationship: MDURATION = DURATION / (1 + y/freq)
    assert_rel(
        &mut eng,
        &format!("=MDURATION({settle},{mature},0.05,0.06,2,0)-DURATION({settle},{mature},0.05,0.06,2,0)/(1+0.06/2)"),
        0.0,
        1e-12,
    );
    // Zero-coupon / discount bills: PRICEDISC <-> YIELDDISC & RECEIVED <-> INTRATE
    assert_rel(
        &mut eng,
        "=YIELDDISC(DATE(2024,2,1),DATE(2024,8,1),PRICEDISC(DATE(2024,2,1),DATE(2024,8,1),0.04,100,2),100,2)",
        0.04 / (1.0 - 0.04 * (182.0 / 360.0)),
        1e-8,
    );
    assert_rel(
        &mut eng,
        "=DISC(DATE(2024,2,1),DATE(2024,8,1),97.9,100,2)",
        (100.0 - 97.9) / 100.0 / (182.0 / 360.0),
        1e-8,
    );
    assert_rel(
        &mut eng,
        "=INTRATE(DATE(2024,1,1),DATE(2024,7,1),1000,RECEIVED(DATE(2024,1,1),DATE(2024,7,1),1000,0.05,2),2)",
        0.05 / (1.0 - 0.05 * (182.0 / 360.0)),
        1e-8,
    );
    let pm = match eval(
        &mut eng,
        "=PRICEMAT(DATE(2024,3,1),DATE(2024,9,1),DATE(2024,1,1),0.05,0.06,2)",
    ) {
        EvaluatedCellValue::Number(n) => n,
        other => panic!("{other:?}"),
    };
    assert!(pm > 90.0 && pm < 110.0, "PRICEMAT sanity: {pm}");
    assert_rel(
        &mut eng,
        "=YIELDMAT(DATE(2024,3,1),DATE(2024,9,1),DATE(2024,1,1),0.05,PRICEMAT(DATE(2024,3,1),DATE(2024,9,1),DATE(2024,1,1),0.05,0.06,2),2)",
        0.06,
        1e-8,
    );
    // US 30/360: 2024-01-01 to 2024-04-01 = 90 days -> 1000 * 0.06 * 90 / 360 = 15
    assert_rel(
        &mut eng,
        "=ACCRINT(DATE(2024,1,1),DATE(2024,7,1),DATE(2024,4,1),0.06,1000,2,0)",
        15.0,
        1e-12,
    );
    assert_rel(
        &mut eng,
        "=ACCRINTM(DATE(2024,1,1),DATE(2024,7,1),0.06,1000,2)",
        1000.0 * 0.06 * (182.0 / 360.0),
        1e-9,
    );
    // Treasury bills: TBILLPRICE & TBILLYIELD
    assert_rel(
        &mut eng,
        "=TBILLYIELD(DATE(2024,1,2),DATE(2024,4,1),TBILLPRICE(DATE(2024,1,2),DATE(2024,4,1),0.05))",
        // Exact BEY-style conversion: (100 - P)/P * (360 / DSM)
        (0.05 * 90.0 / 360.0) / (1.0 - 0.05 * 90.0 / 360.0) * (360.0 / 90.0),
        1e-8,
    );
    // DSM = 90 <= 182 -> (365 * 0.05) / (360 - 0.05 * 90)
    assert_rel(
        &mut eng,
        "=TBILLEQ(DATE(2024,1,2),DATE(2024,4,1),0.05)",
        (365.0 * 0.05) / (360.0 - 0.05 * 90.0),
        1e-12,
    );
    // Odd period bonds: PRICE & YIELD roundtrips (maturity aligned on semi-annual first_coupon cycle)
    assert_rel(
        &mut eng,
        "=ODDFYIELD(DATE(2024,3,1),DATE(2029,10,1),DATE(2024,1,1),DATE(2024,10,1),0.05,ODDFPRICE(DATE(2024,3,1),DATE(2029,10,1),DATE(2024,1,1),DATE(2024,10,1),0.05,0.06,100,2,0),100,2,0)",
        0.06,
        1e-6,
    );
    assert_rel(
        &mut eng,
        "=ODDLYIELD(DATE(2025,12,1),DATE(2026,5,1),DATE(2025,11,1),0.05,ODDLPRICE(DATE(2025,12,1),DATE(2026,5,1),DATE(2025,11,1),0.05,0.06,100,2,0),100,2,0)",
        0.06,
        1e-6,
    );
    assert_err(
        &mut eng,
        "=PRICE(DATE(2025,1,1),DATE(2024,1,1),0.05,0.06,100,2,0)",
        FormulaError::Num,
    );
}
