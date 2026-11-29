use super::{assert_bool, assert_err, assert_num, assert_text};
use easyoffice_sheet::{FormulaError, SheetEngine};

#[test]
fn array_shaping_and_selection_identities() {
    let mut eng = SheetEngine::new("S");
    // Strict ARRAYTOTEXT(...,1) preserves ';' row delimiters vs ',' column delimiters
    assert_text(
        &mut eng,
        "=ARRAYTOTEXT(VSTACK(HSTACK(1,2),HSTACK(3,4)),1)",
        "{1,2;3,4}",
    );
    assert_text(
        &mut eng,
        "=ARRAYTOTEXT(TAKE(DROP(VSTACK(HSTACK(1,2),HSTACK(3,4),HSTACK(5,6)),1),2,1),1)",
        "{3;5}",
    );
    assert_text(
        &mut eng,
        "=ARRAYTOTEXT(CHOOSEROWS(VSTACK(10,20,30,40),4,-2),1)",
        "{40;30}",
    );
    assert_text(
        &mut eng,
        "=ARRAYTOTEXT(CHOOSECOLS(HSTACK(10,20,30,40),-1,2),1)",
        "{40,20}",
    );
    assert_text(
        &mut eng,
        "=ARRAYTOTEXT(EXPAND(HSTACK(1,2),2,3,\"x\"),1)",
        "{1,2,\"x\";\"x\",\"x\",\"x\"}",
    );
    assert_text(&mut eng, "=ARRAYTOTEXT(TOCOL(HSTACK(1,2,3)),1)", "{1;2;3}");
    assert_text(&mut eng, "=ARRAYTOTEXT(TOROW(VSTACK(1,2,3)),1)", "{1,2,3}");
    assert_text(
        &mut eng,
        "=ARRAYTOTEXT(WRAPROWS(SEQUENCE(1,5),2,0),1)",
        "{1,2;3,4;5,0}",
    );
    assert_text(
        &mut eng,
        "=ARRAYTOTEXT(WRAPCOLS(SEQUENCE(5),2,\"_\"),1)",
        "{1,3,5;2,4,\"_\"}",
    );

    assert_num(
        &mut eng,
        "=SUM(SORT(UNIQUE(VSTACK(3,1,3,2,1))))",
        6.0,
        1e-12,
    );
    assert_text(
        &mut eng,
        "=ARRAYTOTEXT(SORTBY(HSTACK(\"b\",\"c\",\"a\"),HSTACK(2,3,1)),0)",
        "a, b, c",
    );
    assert_text(
        &mut eng,
        "=ARRAYTOTEXT(FILTER(VSTACK(10,20,30),VSTACK(TRUE,FALSE,TRUE)),1)",
        "{10;30}",
    );
    assert_err(
        &mut eng,
        "=FILTER(VSTACK(1,2),VSTACK(FALSE,FALSE))",
        FormulaError::Calc,
    );
}

#[test]
fn lambda_let_combinators_and_trimrange() {
    let mut eng = SheetEngine::new("S");
    assert_num(&mut eng, "=LET(x,3,y,4,SQRT(x*x+y*y))", 5.0, 1e-12);
    assert_num(&mut eng, "=LAMBDA(a,b,a*b)(6,7)", 42.0, 1e-12);
    assert_bool(&mut eng, "=LAMBDA([x],ISOMITTED(x))()", true);
    assert_bool(&mut eng, "=LAMBDA([x],ISOMITTED(x))(10)", false);
    assert_num(
        &mut eng,
        "=SUM(MAP(SEQUENCE(4),LAMBDA(k,k*k)))",
        1.0 + 4.0 + 9.0 + 16.0,
        1e-12,
    );
    assert_num(
        &mut eng,
        "=REDUCE(0,SEQUENCE(5),LAMBDA(acc,v,acc+v))",
        15.0,
        1e-12,
    );
    assert_text(
        &mut eng,
        "=ARRAYTOTEXT(SCAN(0,SEQUENCE(1,4),LAMBDA(acc,v,acc+v)),1)",
        "{1,3,6,10}",
    );
    assert_num(
        &mut eng,
        "=SUM(MAKEARRAY(3,4,LAMBDA(r,c,r*10+c)))",
        (11 + 12 + 13 + 14 + 21 + 22 + 23 + 24 + 31 + 32 + 33 + 34) as f64,
        1e-12,
    );
    assert_text(
        &mut eng,
        "=ARRAYTOTEXT(BYROW(MAKEARRAY(2,3,LAMBDA(r,c,r+c)),LAMBDA(row,SUM(row))),1)",
        "{9;12}",
    );
    assert_text(
        &mut eng,
        "=ARRAYTOTEXT(BYCOL(MAKEARRAY(2,3,LAMBDA(r,c,r+c)),LAMBDA(col,SUM(col))),1)",
        "{5,7,9}",
    );

    eng.set_cell("B2", "5").unwrap();
    eng.set_cell("C3", "7").unwrap();
    assert_num(&mut eng, "=ROWS(TRIMRANGE(A1:E6))", 2.0, 1e-12);
    assert_num(&mut eng, "=COLUMNS(TRIMRANGE(A1:E6))", 2.0, 1e-12);
    assert_num(&mut eng, "=ROWS(RANDARRAY(3,2,1,10,TRUE))", 3.0, 1e-12);
    assert_bool(
        &mut eng,
        "=LET(r,RANDARRAY(2,2,0,1,FALSE),AND(ROWS(r)=2,COLUMNS(r)=2,MIN(r)>=0,MAX(r)<=1))",
        true,
    );
}

#[test]
fn subtotal_codes_1_to_11_and_101_to_111_with_aggregate() {
    let mut eng = SheetEngine::new("S");
    for (r, v) in [(1, "10"), (2, "20"), (3, "30"), (4, "40")] {
        eng.set_cell(&format!("A{r}"), v).unwrap();
    }
    eng.set_cell("A5", "=SUBTOTAL(9,A1:A4)").unwrap();
    assert_num(&mut eng, "=SUBTOTAL(9,A1:A5)", 100.0, 1e-12);
    assert_num(&mut eng, "=SUBTOTAL(1,A1:A4)", 25.0, 1e-12);
    assert_num(&mut eng, "=SUBTOTAL(109,A1:A4)", 100.0, 1e-12);
    assert_num(&mut eng, "=SUBTOTAL(2,A1:A4)", 4.0, 1e-12);
    assert_num(&mut eng, "=SUBTOTAL(3,A1:A4)", 4.0, 1e-12);
    assert_num(&mut eng, "=SUBTOTAL(4,A1:A4)", 40.0, 1e-12);
    assert_num(&mut eng, "=SUBTOTAL(5,A1:A4)", 10.0, 1e-12);
    assert_num(&mut eng, "=SUBTOTAL(6,A1:A4)", 240_000.0, 1e-9);
    assert_num(&mut eng, "=AGGREGATE(9,4,A1:A4)", 100.0, 1e-12);
}
