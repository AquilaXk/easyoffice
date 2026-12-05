//! 가상 분석·해 찾기·빠른 채우기 명령(PD-464): 세션의 통합 문서로 계산하고, 상한·잘못된 요청·취소를 거부한다.

use easyoffice_app::EasyOfficeIpcRouter;

fn call(payload: &str) -> Result<String, easyoffice_formats::EasyOfficeError> {
    EasyOfficeIpcRouter::dispatch("evaluate_sheet", payload)
}

fn open(cells: &str) -> String {
    let opened = call(r#"{"sessionAction":"open","sheets":["S"]}"#).unwrap();
    let marker = "\"session\":\"";
    let start = opened.find(marker).unwrap() + marker.len();
    let id = opened[start..opened[start..].find('"').unwrap() + start].to_string();
    call(&format!(
        r#"{{"sessionAction":"apply","session":"{id}","recalc":true,"changes":[{cells}]}}"#
    ))
    .unwrap();
    id
}

fn cell(a1: &str, value: &str) -> String {
    format!(r#"{{"sheet":"S","cell":"{a1}","value":"{value}"}}"#)
}

fn what_if(id: &str, body: &str) -> Result<String, easyoffice_formats::EasyOfficeError> {
    call(&format!(
        r#"{{"sessionAction":"whatIf","session":"{id}",{body}}}"#
    ))
}

#[test]
fn data_table_reads_the_session_workbook() {
    let cells = [
        cell("A1", "1"),
        cell("B1", "=A1*2"),
        cell("A2", "5"),
        cell("A3", "7"),
    ]
    .join(",");
    let id = open(&cells);
    let answer = what_if(
        &id,
        r#""op":"dataTable","job":"d1","sheet":"S","top":0,"left":0,"bottom":2,"right":1,"colInput":"A1""#,
    )
    .unwrap();
    assert!(answer.contains(r#""values":["10","14"]"#), "{answer}");
    assert!(answer.contains(r#""evaluations":2"#), "{answer}");
}

#[test]
fn scenario_summary_and_solver_answer_through_the_session() {
    let cells = [
        cell("A1", "0"),
        cell("A2", "0"),
        cell("B1", "=3*A1+2*A2"),
        cell("C1", "=A1+A2"),
        cell("C2", "=A1+3*A2"),
        cell("C3", "=A1"),
    ]
    .join(",");
    let id = open(&cells);
    let summary = what_if(
        &id,
        r#""op":"scenarioSummary","job":"s1","sheet":"S","results":["B1"],"scenarios":[{"name":"높음","changes":[{"cell":"A1","value":"4"}]}]"#,
    )
    .unwrap();
    assert!(
        summary.contains(r#""current":["0"]"#) && summary.contains(r#""scenarios":[["12"]]"#),
        "{summary}"
    );
    let solved = what_if(
        &id,
        r#""op":"solve","sheet":"S","job":"t1","objective":"B1","goal":"max","variables":["A1:A2"],"method":"lp","nonNegative":true,
           "constraints":[{"lhs":"C1","rel":"<=","rhs":4},{"lhs":"C2","rel":"<=","rhs":6},{"lhs":"C3","rel":"<=","rhs":3}]"#,
    )
    .unwrap();
    assert!(
        solved.contains(r#""status":"optimal""#) && solved.contains(r#""cells":["A1","A2"]"#),
        "{solved}"
    );
    assert!(solved.contains(r#""objective":11"#), "{solved}");
}

#[test]
fn flash_fill_needs_no_session_and_cancel_of_an_unknown_job_is_harmless() {
    let answer = call(
        r#"{"sessionAction":"whatIf","op":"flashFill","examples":[{"inputs":["Kim Minsu"],"output":"Minsu"}],"rows":[["Lee Jisoo"],["x"]]}"#,
    )
    .unwrap();
    assert_eq!(answer, r#"{"values":["Jisoo",null]}"#);
    let cancelled = call(r#"{"sessionAction":"whatIf","op":"cancel","job":"none"}"#).unwrap();
    assert_eq!(cancelled, r#"{"cancelled":false}"#);
}

#[test]
fn hostile_requests_are_refused_and_a_lost_session_answers_expired() {
    let id = open(&cell("A1", "1"));
    let huge = what_if(
        &id,
        r#""op":"solve","sheet":"S","job":"t2","objective":"A1","goal":"max","variables":["A1:XFD1048576"],"method":"lp","constraints":[]"#,
    );
    assert!(huge.is_err(), "{huge:?}");
    let wide = what_if(
        &id,
        r#""op":"dataTable","job":"d2","sheet":"S","top":0,"left":0,"bottom":5000,"right":5000,"colInput":"Z1""#,
    );
    assert!(wide.is_err(), "{wide:?}");
    let no_job = what_if(
        &id,
        r#""op":"dataTable","sheet":"S","top":0,"left":0,"bottom":1,"right":1,"colInput":"Z1""#,
    );
    assert!(
        no_job.is_err(),
        "a data table without a job name cannot be cancelled and is refused"
    );
    assert!(what_if(&id, r#""op":"nope""#).is_err());
    assert!(what_if(&id, r#""op":"solve","sheet":"S","job":"","objective":"A1","goal":"max","variables":["A1"],"method":"lp","constraints":[]"#).is_err());
    let gone = what_if(
        "no-such-session",
        r#""op":"dataTable","job":"d3","sheet":"S","top":0,"left":0,"bottom":1,"right":1,"colInput":"Z1""#,
    )
    .unwrap();
    assert_eq!(gone, r#"{"expired":true}"#);
}
