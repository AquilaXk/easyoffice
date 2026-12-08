//! 해 찾기 옵션(정밀도·수렴·반복·정수 최적성·자동 배율)과 보고서(응답·민감도·한계) 시험(PD-476).

use easyoffice_sheet::whatif::solver::{
    solve, Constraint, Goal, Method, Relation, Rhs, SolveStatus, SolverOptions, SolverProblem,
    MAX_ITERATIONS,
};
use easyoffice_sheet::whatif::{CellAddr, WhatIfError};
use easyoffice_sheet::WorkbookEngine;
use std::sync::atomic::AtomicBool;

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

#[test]
fn solver_options_rejects_invalid_bounds_fail_closed() {
    let wb = book(&[("A1", "0"), ("B1", "=A1")]);
    let cancel = AtomicBool::new(false);
    let bad_cases = [
        SolverOptions {
            precision: 0.0,
            ..SolverOptions::default()
        },
        SolverOptions {
            precision: 1.5,
            ..SolverOptions::default()
        },
        SolverOptions {
            precision: f64::NAN,
            ..SolverOptions::default()
        },
        SolverOptions {
            convergence: -1e-4,
            ..SolverOptions::default()
        },
        SolverOptions {
            max_iterations: 0,
            ..SolverOptions::default()
        },
        SolverOptions {
            max_iterations: MAX_ITERATIONS + 1,
            ..SolverOptions::default()
        },
        SolverOptions {
            integer_tolerance: -0.01,
            ..SolverOptions::default()
        },
        SolverOptions {
            integer_tolerance: 1.01,
            ..SolverOptions::default()
        },
    ];
    for opts in bad_cases {
        let p = SolverProblem {
            objective: cell("B1"),
            goal: Goal::Max,
            variables: vec![cell("A1")],
            constraints: vec![le("A1", 10.0)],
            method: Method::SimplexLp,
            assume_non_negative: true,
            options: opts,
            include_report: false,
        };
        assert!(
            matches!(solve(&wb, &p, &cancel), Err(WhatIfError::Invalid(_))),
            "expected Invalid for {opts:?}"
        );
    }
}

#[test]
fn lp_report_computes_answer_sensitivity_and_limits() {
    // max 3x + 2y, s.t. x + y <= 4, x <= 3, x, y >= 0 -> x = 3, y = 1, obj = 11.
    let wb = book(&[
        ("A1", "0"),
        ("A2", "0"),
        ("B1", "=3*A1+2*A2"),
        ("C1", "=A1+A2"),
        ("C2", "=A1"),
    ]);
    let p = SolverProblem {
        objective: cell("B1"),
        goal: Goal::Max,
        variables: vec![cell("A1"), cell("A2")],
        constraints: vec![le("C1", 4.0), le("C2", 3.0)],
        method: Method::SimplexLp,
        assume_non_negative: true,
        options: SolverOptions::default(),
        include_report: true,
    };
    let outcome = solve(&wb, &p, &AtomicBool::new(false)).unwrap();
    assert_eq!(outcome.status, SolveStatus::Optimal);
    let rep = outcome.report.expect("report requested");
    assert_eq!(rep.objective_cell, "B1");
    assert!((rep.initial_objective - 0.0).abs() < 1e-9);
    assert!((rep.final_objective - 11.0).abs() < 1e-6);

    // Variables: A1=3 (obj coef 3, limits [0, 3], obj [2, 11]), A2=1 (obj coef 2, limits [0, 1], obj [9, 11]).
    assert_eq!(rep.variables.len(), 2);
    let vx = &rep.variables[0];
    let vy = &rep.variables[1];
    assert_eq!(vx.cell, "A1");
    assert!((vx.final_val - 3.0).abs() < 1e-6);
    assert!((vx.obj_coef.unwrap() - 3.0).abs() < 1e-5);
    assert!(vx.reduced_cost.unwrap().abs() < 1e-5);
    assert!((vx.lower_limit.unwrap() - 0.0).abs() < 1e-5);
    assert!((vx.lower_obj.unwrap() - 2.0).abs() < 1e-5);
    assert!((vx.upper_limit.unwrap() - 3.0).abs() < 1e-5);
    assert!((vx.upper_obj.unwrap() - 11.0).abs() < 1e-5);

    assert_eq!(vy.cell, "A2");
    assert!((vy.final_val - 1.0).abs() < 1e-6);
    assert!((vy.obj_coef.unwrap() - 2.0).abs() < 1e-5);
    assert!(vy.reduced_cost.unwrap().abs() < 1e-5);
    assert!((vy.lower_limit.unwrap() - 0.0).abs() < 1e-5);
    assert!((vy.lower_obj.unwrap() - 9.0).abs() < 1e-5);
    assert!((vy.upper_limit.unwrap() - 1.0).abs() < 1e-5);
    assert!((vy.upper_obj.unwrap() - 11.0).abs() < 1e-5);

    // Constraints: C1 (x+y<=4) shadow price = 2, C2 (x<=3) shadow price = 1; both binding with 0 slack.
    assert_eq!(rep.constraints.len(), 2);
    assert!(rep.constraints[0].binding);
    assert!(rep.constraints[0].slack.abs() < 1e-6);
    assert!((rep.constraints[0].shadow_price.unwrap() - 2.0).abs() < 1e-3);
    assert!(rep.constraints[1].binding);
    assert!(rep.constraints[1].slack.abs() < 1e-6);
    assert!((rep.constraints[1].shadow_price.unwrap() - 1.0).abs() < 1e-3);
}

#[test]
fn grg_auto_scaling_and_max_iterations_respect_options() {
    // min (x - 1000)^2 + (1000*y - 1)^2, x >= 0, y >= 0 -> x = 1000, y = 0.001, obj = 0.
    let wb = book(&[
        ("A1", "500"),
        ("A2", "0.005"),
        ("B1", "=(A1-1000)^2+(1000*A2-1)^2"),
    ]);
    let p = SolverProblem {
        objective: cell("B1"),
        goal: Goal::Min,
        variables: vec![cell("A1"), cell("A2")],
        constraints: vec![],
        method: Method::Grg,
        assume_non_negative: true,
        options: SolverOptions {
            precision: 1e-6,
            convergence: 1e-6,
            max_iterations: 400,
            integer_tolerance: 0.01,
            auto_scaling: true,
        },
        include_report: true,
    };
    let outcome = solve(&wb, &p, &AtomicBool::new(false)).unwrap();
    assert!(
        matches!(
            outcome.status,
            SolveStatus::Converged | SolveStatus::Optimal
        ),
        "unexpected status {:?}",
        outcome.status
    );
    assert!(
        (outcome.values[0] - 1000.0).abs() < 1.0,
        "x={}",
        outcome.values[0]
    );
    assert!(
        (outcome.values[1] - 0.001).abs() < 1e-3,
        "y={}",
        outcome.values[1]
    );
    let rep = outcome.report.expect("grg report");
    assert_eq!(rep.objective_cell, "B1");
    assert_eq!(rep.variables.len(), 2);

    // Deterministic iteration budget cap: max_iterations = 1 limits evaluations strictly.
    let mut capped = p;
    capped.options.max_iterations = 1;
    capped.include_report = false;
    let short = solve(&wb, &capped, &AtomicBool::new(false)).unwrap();
    assert_eq!(short.status, SolveStatus::LimitReached);
    assert!(
        short.points <= 21,
        "expected capped evaluations (<=21), got {}",
        short.points
    );
}

#[test]
fn integer_lp_limits_report_keeps_valid_bounds_at_integer_optimum() {
    // max 3x + 2y, s.t. x + y <= 4, x <= 3, x,y integer >= 0 -> x=3, y=1.
    let wb = book(&[
        ("A1", "0"),
        ("A2", "0"),
        ("B1", "=3*A1+2*A2"),
        ("C1", "=A1+A2"),
        ("C2", "=A1"),
    ]);
    let p = SolverProblem {
        objective: cell("B1"),
        goal: Goal::Max,
        variables: vec![cell("A1"), cell("A2")],
        constraints: vec![
            le("C1", 4.0),
            le("C2", 3.0),
            Constraint {
                lhs: vec![cell("A1"), cell("A2")],
                relation: Relation::Int,
                rhs: Rhs::None,
            },
        ],
        method: Method::SimplexLp,
        assume_non_negative: true,
        options: SolverOptions::default(),
        include_report: true,
    };
    let outcome = solve(&wb, &p, &AtomicBool::new(false)).unwrap();
    assert_eq!(outcome.status, SolveStatus::Optimal);
    let rep = outcome.report.expect("integer lp report");
    for v in &rep.variables {
        assert!(v.integer);
        let lo = v.lower_limit.expect("lower limit");
        let hi = v.upper_limit.expect("upper limit");
        assert!(
            lo <= v.final_val && v.final_val <= hi,
            "integer limits inverted for {}: [{lo}, {hi}] vs final {}",
            v.cell,
            v.final_val
        );
    }
}

#[test]
fn grg_cancelled_before_start_with_include_report_returns_cancelled_outcome() {
    let wb = book(&[
        ("A1", "500"),
        ("A2", "0.005"),
        ("B1", "=(A1-1000)^2+(1000*A2-1)^2"),
    ]);
    let p = SolverProblem {
        objective: cell("B1"),
        goal: Goal::Min,
        variables: vec![cell("A1"), cell("A2")],
        constraints: vec![],
        method: Method::Grg,
        assume_non_negative: true,
        options: SolverOptions::default(),
        include_report: true,
    };
    let outcome = solve(&wb, &p, &AtomicBool::new(true))
        .expect("cancelled GRG with include_report must return Ok(Cancelled), not Err");
    assert_eq!(outcome.status, SolveStatus::Cancelled);
    assert_eq!(outcome.values, vec![500.0, 0.005]);
    assert!(outcome.objective.is_none());
    assert!(outcome.report.is_none());
}

#[test]
fn lp_sensitivity_report_handles_zero_coef_constant_constraint() {
    // max 3x + 2y, s.t. x + y <= 4, C2 (=5) = 5, C3 (=5) >= 5, C4 (=5) <= 5, x,y >= 0.
    // Perturbing constant equality C2 = 5 by either +eps or -eps is infeasible -> shadow_price must be None.
    let wb = book(&[
        ("A1", "0"),
        ("A2", "0"),
        ("B1", "=3*A1+2*A2"),
        ("C1", "=A1+A2"),
        ("C2", "5"),
        ("C3", "5"),
        ("C4", "5"),
    ]);
    let p = SolverProblem {
        objective: cell("B1"),
        goal: Goal::Max,
        variables: vec![cell("A1"), cell("A2")],
        constraints: vec![
            le("C1", 4.0),
            Constraint {
                lhs: vec![cell("C2")],
                relation: Relation::Eq,
                rhs: Rhs::Number(5.0),
            },
            Constraint {
                lhs: vec![cell("C3")],
                relation: Relation::Ge,
                rhs: Rhs::Number(5.0),
            },
            Constraint {
                lhs: vec![cell("C4")],
                relation: Relation::Le,
                rhs: Rhs::Number(5.0),
            },
        ],
        method: Method::SimplexLp,
        assume_non_negative: true,
        options: SolverOptions::default(),
        include_report: true,
    };
    let outcome = solve(&wb, &p, &AtomicBool::new(false)).unwrap();
    assert_eq!(outcome.status, SolveStatus::Optimal);
    let rep = outcome.report.expect("lp report");
    assert_eq!(rep.constraints.len(), 4);
    assert!(rep.constraints[1].binding);
    assert_eq!(
        rep.constraints[1].shadow_price, None,
        "zero-coef equality constraint becomes infeasible under +/- rhs perturbation"
    );
    assert!(rep.constraints[2].binding);
    assert_eq!(rep.constraints[2].shadow_price, Some(0.0));
    assert!(rep.constraints[3].binding);
    assert_eq!(rep.constraints[3].shadow_price, Some(0.0));
}
