//! 해 찾기(단순 LP·GRG)와 빠른 채우기의 엔진 계산(PD-464).

use easyoffice_sheet::whatif::flash_fill::{fill, learn, Example};
use easyoffice_sheet::whatif::solver::{
    solve, Constraint, Goal, Method, Relation, Rhs, SolveStatus, SolverProblem, MAX_VARIABLES,
};
use easyoffice_sheet::whatif::{CellAddr, WhatIfError};
use easyoffice_sheet::WorkbookEngine;
use std::sync::atomic::{AtomicBool, Ordering};

fn cell(a1: &str) -> CellAddr {
    let at = easyoffice_sheet::PackedCellCoordinate::parse_a1(a1).unwrap();
    CellAddr::new("S", at.row(), at.col()).unwrap()
}

fn book(cells: &[(&str, &str)]) -> WorkbookEngine {
    let mut wb = WorkbookEngine::new();
    wb.add_sheet("S");
    for (a1, raw) in cells {
        wb.set_cell("S", a1, *raw).unwrap();
    }
    wb
}

fn le(lhs: &str, rhs: f64) -> Constraint {
    Constraint {
        lhs: vec![cell(lhs)],
        relation: Relation::Le,
        rhs: Rhs::Number(rhs),
    }
}

fn problem(
    objective: &str,
    goal: Goal,
    vars: &[&str],
    constraints: Vec<Constraint>,
    method: Method,
) -> SolverProblem {
    SolverProblem {
        objective: cell(objective),
        goal,
        variables: vars.iter().map(|v| cell(v)).collect(),
        constraints,
        method,
        assume_non_negative: true,
        options: easyoffice_sheet::whatif::solver::SolverOptions::default(),
        include_report: false,
    }
}

/// max 3x+2y, x+y<=4, x+3y<=6, x<=3 -> x=3, y=1, 11.
fn lp_book() -> WorkbookEngine {
    book(&[
        ("A1", "0"),
        ("A2", "0"),
        ("B1", "=3*A1+2*A2"),
        ("C1", "=A1+A2"),
        ("C2", "=A1+3*A2"),
        ("C3", "=A1"),
    ])
}

fn lp_constraints() -> Vec<Constraint> {
    vec![le("C1", 4.0), le("C2", 6.0), le("C3", 3.0)]
}

#[test]
fn simplex_lp_finds_the_vertex() {
    let p = problem(
        "B1",
        Goal::Max,
        &["A1", "A2"],
        lp_constraints(),
        Method::SimplexLp,
    );
    let out = solve(&lp_book(), &p, &AtomicBool::new(false)).unwrap();
    assert_eq!(out.status, SolveStatus::Optimal);
    assert!(
        (out.values[0] - 3.0).abs() < 1e-6 && (out.values[1] - 1.0).abs() < 1e-6,
        "{:?}",
        out.values
    );
    assert!((out.objective.unwrap() - 11.0).abs() < 1e-6);
    // 변수 2개: 기준점 1 + 걸음 2 + 선형 확인 2 + 결과 확인 1.
    assert_eq!(out.points, 6);
}

#[test]
fn simplex_lp_min_with_greater_equal_and_value_goal() {
    let wb = book(&[
        ("A1", "5"),
        ("A2", "5"),
        ("B1", "=2*A1+3*A2"),
        ("C1", "=A1+A2"),
    ]);
    let ge = Constraint {
        lhs: vec![cell("C1")],
        relation: Relation::Ge,
        rhs: Rhs::Number(10.0),
    };
    let p = problem(
        "B1",
        Goal::Min,
        &["A1", "A2"],
        vec![ge.clone()],
        Method::SimplexLp,
    );
    let out = solve(&wb, &p, &AtomicBool::new(false)).unwrap();
    assert_eq!(out.status, SolveStatus::Optimal);
    assert!((out.objective.unwrap() - 20.0).abs() < 1e-6);
    let p = problem(
        "B1",
        Goal::Value(25.0),
        &["A1", "A2"],
        vec![ge],
        Method::SimplexLp,
    );
    let out = solve(&wb, &p, &AtomicBool::new(false)).unwrap();
    assert_eq!(out.status, SolveStatus::Optimal);
    assert!((out.objective.unwrap() - 25.0).abs() < 1e-6);
}

#[test]
fn simplex_lp_integer_and_binary() {
    // max x+y, 2x+2y<=7, x,y 정수 -> 합 3.
    let wb = book(&[
        ("A1", "0"),
        ("A2", "0"),
        ("B1", "=A1+A2"),
        ("C1", "=2*A1+2*A2"),
    ]);
    let int = Constraint {
        lhs: vec![cell("A1"), cell("A2")],
        relation: Relation::Int,
        rhs: Rhs::None,
    };
    let p = problem(
        "B1",
        Goal::Max,
        &["A1", "A2"],
        vec![le("C1", 7.0), int],
        Method::SimplexLp,
    );
    let out = solve(&wb, &p, &AtomicBool::new(false)).unwrap();
    assert_eq!(out.status, SolveStatus::Optimal);
    assert_eq!(out.objective, Some(3.0));
    assert!(out.values.iter().all(|v| (v - v.round()).abs() < 1e-9));
    let bin = Constraint {
        lhs: vec![cell("A1"), cell("A2")],
        relation: Relation::Bin,
        rhs: Rhs::None,
    };
    let p = problem("B1", Goal::Max, &["A1", "A2"], vec![bin], Method::SimplexLp);
    assert_eq!(
        solve(&wb, &p, &AtomicBool::new(false)).unwrap().objective,
        Some(2.0)
    );
}

#[test]
fn simplex_lp_reports_infeasible_unbounded_and_not_linear() {
    let wb = lp_book();
    let ge = Constraint {
        lhs: vec![cell("C1")],
        relation: Relation::Ge,
        rhs: Rhs::Number(10.0),
    };
    let infeasible = problem(
        "B1",
        Goal::Max,
        &["A1", "A2"],
        vec![le("C1", 4.0), ge],
        Method::SimplexLp,
    );
    assert_eq!(
        solve(&wb, &infeasible, &AtomicBool::new(false))
            .unwrap()
            .status,
        SolveStatus::Infeasible
    );
    let unbounded = problem("B1", Goal::Max, &["A1", "A2"], vec![], Method::SimplexLp);
    assert_eq!(
        solve(&wb, &unbounded, &AtomicBool::new(false))
            .unwrap()
            .status,
        SolveStatus::Unbounded
    );
    let curved = book(&[("A1", "1"), ("B1", "=A1*A1")]);
    let p = problem(
        "B1",
        Goal::Max,
        &["A1"],
        vec![le("B1", 9.0)],
        Method::SimplexLp,
    );
    assert_eq!(
        solve(&curved, &p, &AtomicBool::new(false)).unwrap().status,
        SolveStatus::NotLinear
    );
}

#[test]
fn simplex_lp_follows_a_cell_on_the_right_hand_side() {
    let wb = book(&[
        ("A1", "0"),
        ("B1", "=A1"),
        ("C1", "=A1"),
        ("D1", "7"),
        ("D2", "=D1-2"),
    ]);
    let c = Constraint {
        lhs: vec![cell("C1")],
        relation: Relation::Le,
        rhs: Rhs::Cells(vec![cell("D2")]),
    };
    let p = problem("B1", Goal::Max, &["A1"], vec![c], Method::SimplexLp);
    let out = solve(&wb, &p, &AtomicBool::new(false)).unwrap();
    assert!((out.values[0] - 5.0).abs() < 1e-6);
}

#[test]
fn grg_minimizes_a_smooth_function() {
    let wb = book(&[("A1", "0"), ("A2", "0"), ("B1", "=(A1-3)^2+(A2+1)^2")]);
    let mut p = problem("B1", Goal::Min, &["A1", "A2"], vec![], Method::Grg);
    p.assume_non_negative = false;
    let out = solve(&wb, &p, &AtomicBool::new(false)).unwrap();
    assert_eq!(out.status, SolveStatus::Converged);
    assert!(
        (out.values[0] - 3.0).abs() < 1e-2 && (out.values[1] + 1.0).abs() < 1e-2,
        "{:?}",
        out.values
    );
}

#[test]
fn grg_respects_constraints_and_non_negative_bounds() {
    // min x²+y², x+y>=2 -> (1,1).
    let wb = book(&[
        ("A1", "3"),
        ("A2", "0"),
        ("B1", "=A1^2+A2^2"),
        ("C1", "=A1+A2"),
    ]);
    let ge = Constraint {
        lhs: vec![cell("C1")],
        relation: Relation::Ge,
        rhs: Rhs::Number(2.0),
    };
    let p = problem("B1", Goal::Min, &["A1", "A2"], vec![ge], Method::Grg);
    let out = solve(&wb, &p, &AtomicBool::new(false)).unwrap();
    assert_eq!(out.status, SolveStatus::Converged);
    assert!(
        (out.values[0] - 1.0).abs() < 1e-2 && (out.values[1] - 1.0).abs() < 1e-2,
        "{:?}",
        out.values
    );
    // 최대화: max -(x-2)², 음이 아닌 변수.
    let wb = book(&[("A1", "0"), ("B1", "=0-(A1-2)^2")]);
    let p = problem("B1", Goal::Max, &["A1"], vec![], Method::Grg);
    let out = solve(&wb, &p, &AtomicBool::new(false)).unwrap();
    assert!((out.values[0] - 2.0).abs() < 1e-2, "{out:?}");
}

#[test]
fn grg_refuses_integer_constraints_and_infeasible_problems_are_flagged() {
    let wb = book(&[("A1", "1"), ("B1", "=A1*A1"), ("C1", "=A1")]);
    let int = Constraint {
        lhs: vec![cell("A1")],
        relation: Relation::Int,
        rhs: Rhs::None,
    };
    let p = problem("B1", Goal::Min, &["A1"], vec![int], Method::Grg);
    assert!(matches!(
        solve(&wb, &p, &AtomicBool::new(false)),
        Err(WhatIfError::Invalid(_))
    ));
    let ge = Constraint {
        lhs: vec![cell("C1")],
        relation: Relation::Ge,
        rhs: Rhs::Number(5.0),
    };
    let p = problem(
        "B1",
        Goal::Min,
        &["A1"],
        vec![le("C1", 1.0), ge],
        Method::Grg,
    );
    assert_eq!(
        solve(&wb, &p, &AtomicBool::new(false)).unwrap().status,
        SolveStatus::Infeasible
    );
}

#[test]
fn cancel_flag_stops_both_methods_before_the_first_point() {
    let cancelled = AtomicBool::new(true);
    for method in [Method::SimplexLp, Method::Grg] {
        let p = problem("B1", Goal::Max, &["A1", "A2"], lp_constraints(), method);
        let out = solve(&lp_book(), &p, &cancelled).unwrap();
        assert_eq!(out.status, SolveStatus::Cancelled);
        assert_eq!(out.points, 0);
    }
    assert!(cancelled.load(Ordering::Relaxed));
}

#[test]
fn hostile_sizes_and_cells_are_refused() {
    let wb = lp_book();
    let vars: Vec<String> = (0..=MAX_VARIABLES).map(|i| format!("A{}", i + 1)).collect();
    let names: Vec<&str> = vars.iter().map(String::as_str).collect();
    let p = problem("B1", Goal::Max, &names, vec![], Method::SimplexLp);
    assert!(matches!(
        solve(&wb, &p, &AtomicBool::new(false)),
        Err(WhatIfError::Limit(_))
    ));
    let p = problem("B1", Goal::Max, &["A1", "A1"], vec![], Method::SimplexLp);
    assert!(matches!(
        solve(&wb, &p, &AtomicBool::new(false)),
        Err(WhatIfError::Invalid(_))
    ));
    let p = problem("B1", Goal::Max, &["B1"], vec![], Method::SimplexLp);
    assert!(matches!(
        solve(&wb, &p, &AtomicBool::new(false)),
        Err(WhatIfError::Invalid(_))
    ));
    let many = vec![le("C1", 1.0); 101];
    let p = problem("B1", Goal::Max, &["A1"], many, Method::SimplexLp);
    assert!(matches!(
        solve(&wb, &p, &AtomicBool::new(false)),
        Err(WhatIfError::Limit(_))
    ));
    let text = book(&[("A1", "0"), ("B1", "=\"x\"&A1")]);
    let p = problem("B1", Goal::Max, &["A1"], vec![], Method::SimplexLp);
    assert!(matches!(
        solve(&text, &p, &AtomicBool::new(false)),
        Err(WhatIfError::Invalid(_))
    ));
}

fn ex(inputs: &[&str], output: &str) -> Example {
    Example {
        inputs: inputs.iter().map(|s| s.to_string()).collect(),
        output: output.to_string(),
    }
}

fn rows(inputs: &[&[&str]]) -> Vec<Vec<String>> {
    inputs
        .iter()
        .map(|r| r.iter().map(|s| s.to_string()).collect())
        .collect()
}

#[test]
fn flash_fill_splits_and_recombines_names() {
    let got = fill(
        &[ex(&["Kim Minsu"], "Minsu")],
        &rows(&[&["Lee Jisoo"], &["Park Ha Eun"]]),
    )
    .unwrap();
    assert_eq!(got, vec![Some("Jisoo".into()), Some("Ha".into())]);
    let got = fill(
        &[
            ex(&["Kim Minsu"], "Minsu, Kim"),
            ex(&["Lee Jisoo"], "Jisoo, Lee"),
        ],
        &rows(&[&["Choi Dana"]]),
    )
    .unwrap();
    assert_eq!(got, vec![Some("Dana, Choi".into())]);
}

#[test]
fn flash_fill_handles_case_prefix_and_two_columns() {
    let got = fill(
        &[ex(&["hong gil dong"], "Hong Gil Dong")],
        &rows(&[&["kim ba"]]),
    )
    .unwrap();
    assert_eq!(got, vec![Some("Kim Ba".into())]);
    let got = fill(&[ex(&["홍길동"], "홍")], &rows(&[&["김철수"], &["이영"]])).unwrap();
    assert_eq!(got, vec![Some("김".into()), Some("이".into())]);
    let got = fill(
        &[
            ex(&["Kim", "Minsu"], "K.Minsu"),
            ex(&["Lee", "Jisoo"], "L.Jisoo"),
        ],
        &rows(&[&["Park", "Ha"]]),
    )
    .unwrap();
    assert_eq!(got, vec![Some("P.Ha".into())]);
    let got = fill(&[ex(&["abc@site.com"], "SITE")], &rows(&[&["x@mail.org"]])).unwrap();
    assert_eq!(got, vec![Some("MAIL".into())]);
}

#[test]
fn flash_fill_gives_up_without_a_rule_and_rejects_hostile_input() {
    assert_eq!(learn(&[ex(&["abc"], "zzz")]).unwrap(), None);
    assert_eq!(
        fill(&[ex(&["abc"], "zzz")], &rows(&[&["q"]])).unwrap(),
        vec![None]
    );
    assert!(matches!(
        learn(&[ex(&["a"], "a"), ex(&["a", "b"], "a")]),
        Err(WhatIfError::Invalid(_))
    ));
    let long = "x".repeat(300);
    assert!(matches!(
        learn(&[ex(&[&long], "x")]),
        Err(WhatIfError::Limit(_))
    ));
    let examples: Vec<Example> = (0..=100).map(|_| ex(&["a"], "a")).collect();
    assert!(
        matches!(learn(&examples), Err(WhatIfError::Limit(_))),
        "101 examples are past the limit"
    );
    assert!(learn(&examples[..100]).is_ok());
    let many: Vec<Vec<String>> = vec![vec!["a".into()]; 10_001];
    assert!(matches!(
        fill(&[ex(&["a"], "a")], &many),
        Err(WhatIfError::Limit(_))
    ));
}
