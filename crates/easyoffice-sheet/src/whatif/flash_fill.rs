//! 데이터 ▸ 데이터 도구 ▸ 빠른 채우기(Ctrl+E): 예시 몇 줄에서 이웃 열의 글자를 바꾸는 규칙을 찾아 나머지 줄에 적용한다.
//!
//! 규칙은 원자의 열이다. 원자는 `상수 글자`이거나 `입력 열의 일부`(전체·구분 글자로 나눈 n번째 조각·앞 n글자·뒤 n글자)에
//! 대소문자 변환(그대로·대문자·소문자·단어 첫 글자 대문자)을 건 것이다. 모든 예시를 정확히 되풀이하는 가장 싼 규칙을 깊이 우선으로
//! 찾는다. 찾는 데 쓰는 마디는 [`MAX_NODES`]개까지이고 넘으면 규칙이 없다고 답한다(Fail-Closed). 입력 열이 하나도 쓰이지 않는
//! 규칙(상수만)은 채우기로 보지 않는다.

use super::WhatIfError;

pub const MAX_ROWS: usize = 10_000;
pub const MAX_EXAMPLES: usize = 100;
pub const MAX_INPUT_COLUMNS: usize = 8;
pub const MAX_CELL_CHARS: usize = 256;
pub const MAX_NODES: u64 = 200_000;
const MAX_ATOMS: usize = 10;
const MAX_CONST_CHARS: usize = 16;
const MAX_FIXED_CHARS: usize = 4;
const TOKEN_INDEXES: [i8; 5] = [0, 1, 2, -1, -2];

#[derive(Debug, Clone, PartialEq)]
pub enum Delim {
    Char(char),
    NonAlnum,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Extract {
    Whole,
    Token { delim: Delim, index: i8 },
    Prefix(usize),
    Suffix(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Keep,
    Upper,
    Lower,
    Proper,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Atom {
    Const(String),
    Part {
        col: usize,
        extract: Extract,
        case: Case,
    },
}

/// 예시 한 줄: 입력 열의 글자들과 사용자가 적은 결과.
#[derive(Debug, Clone)]
pub struct Example {
    pub inputs: Vec<String>,
    pub output: String,
}

/// 찾은 규칙.
#[derive(Debug, Clone, PartialEq)]
pub struct Program(pub Vec<Atom>);

fn split_tokens(s: &str, delim: &Delim) -> Vec<String> {
    match delim {
        Delim::Char(c) => s.split(*c).map(str::to_string).collect(),
        Delim::NonAlnum => s
            .split(|ch: char| !ch.is_alphanumeric())
            .filter(|t| !t.is_empty())
            .map(str::to_string)
            .collect(),
    }
}

fn extract(extract: &Extract, s: &str) -> Option<String> {
    let text = match extract {
        Extract::Whole => s.to_string(),
        Extract::Token { delim, index } => {
            let tokens = split_tokens(s, delim);
            let at = if *index >= 0 {
                usize::try_from(*index).ok()?
            } else {
                tokens
                    .len()
                    .checked_sub(usize::try_from(-i32::from(*index)).ok()?)?
            };
            tokens.get(at)?.clone()
        }
        Extract::Prefix(n) => {
            let chars: Vec<char> = s.chars().collect();
            (chars.len() > *n).then(|| chars[..*n].iter().collect())?
        }
        Extract::Suffix(n) => {
            let chars: Vec<char> = s.chars().collect();
            (chars.len() > *n).then(|| chars[chars.len() - *n..].iter().collect())?
        }
    };
    (!text.is_empty()).then_some(text)
}

fn apply_case(case: Case, s: &str) -> String {
    match case {
        Case::Keep => s.to_string(),
        Case::Upper => s.to_uppercase(),
        Case::Lower => s.to_lowercase(),
        Case::Proper => {
            let mut out = String::with_capacity(s.len());
            let mut word_start = true;
            for ch in s.chars() {
                if ch.is_alphanumeric() {
                    if word_start {
                        out.extend(ch.to_uppercase());
                    } else {
                        out.extend(ch.to_lowercase());
                    }
                    word_start = false;
                } else {
                    out.push(ch);
                    word_start = true;
                }
            }
            out
        }
    }
}

impl Atom {
    fn eval(&self, inputs: &[String]) -> Option<String> {
        match self {
            Self::Const(s) => Some(s.clone()),
            Self::Part {
                col,
                extract: e,
                case,
            } => Some(apply_case(*case, &extract(e, inputs.get(*col)?)?)),
        }
    }
}

impl Program {
    /// 새 줄에 규칙을 적용한다. 조각을 못 꺼내면(없는 토큰 등) `None`.
    pub fn apply(&self, inputs: &[String]) -> Option<String> {
        self.0.iter().map(|atom| atom.eval(inputs)).collect()
    }
}

struct Candidate {
    atom: Atom,
    cost: f64,
    outs: Vec<Option<Vec<char>>>,
}

fn extract_cost(e: &Extract) -> f64 {
    match e {
        Extract::Whole => 1.0,
        Extract::Token { .. } => 1.1,
        Extract::Prefix(_) | Extract::Suffix(_) => 1.5,
    }
}

fn candidates(examples: &[Example], columns: usize) -> Vec<Candidate> {
    let mut delims: Vec<char> = Vec::new();
    for ch in examples
        .iter()
        .flat_map(|e| e.inputs.iter())
        .flat_map(|s| s.chars())
    {
        if !ch.is_alphanumeric() && !delims.contains(&ch) && delims.len() < 6 {
            delims.push(ch);
        }
    }
    let mut extracts = vec![Extract::Whole];
    for delim in delims
        .iter()
        .map(|c| Delim::Char(*c))
        .chain([Delim::NonAlnum])
    {
        for index in TOKEN_INDEXES {
            extracts.push(Extract::Token {
                delim: delim.clone(),
                index,
            });
        }
    }
    extracts.extend((1..=MAX_FIXED_CHARS).map(Extract::Prefix));
    extracts.extend((1..=MAX_FIXED_CHARS).map(Extract::Suffix));
    let mut out: Vec<Candidate> = Vec::new();
    for case in [Case::Keep, Case::Upper, Case::Lower, Case::Proper] {
        for e in &extracts {
            for col in 0..columns {
                let atom = Atom::Part {
                    col,
                    extract: e.clone(),
                    case,
                };
                let outs: Vec<Option<Vec<char>>> = examples
                    .iter()
                    .map(|ex| atom.eval(&ex.inputs).map(|s| s.chars().collect()))
                    .collect();
                if outs.iter().any(Option::is_none) || out.iter().any(|c| c.outs == outs) {
                    continue;
                }
                let cost = extract_cost(e) + if case == Case::Keep { 0.0 } else { 0.2 };
                out.push(Candidate { atom, cost, outs });
            }
        }
    }
    out
}

struct Search<'a> {
    cands: &'a [Candidate],
    targets: Vec<Vec<char>>,
    nodes: u64,
    best: Option<(f64, Vec<Atom>)>,
}

impl Search<'_> {
    fn go(&mut self, cursors: &mut [usize], path: &mut Vec<Atom>, cost: f64) {
        if self.nodes >= MAX_NODES || self.best.as_ref().is_some_and(|(b, _)| cost >= *b) {
            return;
        }
        self.nodes += 1;
        if cursors
            .iter()
            .zip(&self.targets)
            .all(|(c, t)| *c == t.len())
        {
            if path.iter().any(|a| matches!(a, Atom::Part { .. })) {
                self.best = Some((cost, path.clone()));
            }
            return;
        }
        if path.len() >= MAX_ATOMS
            || cursors
                .iter()
                .zip(&self.targets)
                .any(|(c, t)| *c >= t.len())
        {
            return;
        }
        for cand in self.cands {
            let Some(next) = self.advance(cursors, |e| cand.outs[e].as_deref()) else {
                continue;
            };
            path.push(cand.atom.clone());
            self.recurse(&next, path, cost + cand.cost);
            path.pop();
        }
        if matches!(path.last(), Some(Atom::Const(_))) {
            return;
        }
        let rest: Vec<char> = self.targets[0][cursors[0]..]
            .iter()
            .take(MAX_CONST_CHARS)
            .copied()
            .collect();
        for len in 1..=rest.len() {
            let text = &rest[..len];
            let Some(next) = self.advance(cursors, |_| Some(text)) else {
                continue;
            };
            path.push(Atom::Const(text.iter().collect()));
            self.recurse(&next, path, cost + 1.2 + 0.1 * len as f64);
            path.pop();
        }
    }

    fn recurse(&mut self, cursors: &[usize], path: &mut Vec<Atom>, cost: f64) {
        let mut next = cursors.to_vec();
        self.go(&mut next, path, cost);
    }

    /// 예시마다 `piece(e)`가 그 줄 결과의 현재 자리에서 시작하면 그만큼 나아간 자리들을 돌려준다.
    fn advance<'p>(
        &self,
        cursors: &[usize],
        piece: impl Fn(usize) -> Option<&'p [char]>,
    ) -> Option<Vec<usize>> {
        cursors
            .iter()
            .enumerate()
            .map(|(e, &at)| {
                let p = piece(e).filter(|p| !p.is_empty())?;
                self.targets[e][at..].starts_with(p).then_some(at + p.len())
            })
            .collect()
    }
}

/// 예시들을 모두 되풀이하는 가장 싼 규칙. 없으면 `Ok(None)`.
pub fn learn(examples: &[Example]) -> Result<Option<Program>, WhatIfError> {
    let Some(first) = examples.first() else {
        return Ok(None);
    };
    if examples.len() > MAX_EXAMPLES {
        return Err(WhatIfError::Limit(format!(
            "빠른 채우기: 예시는 {MAX_EXAMPLES}줄까지 읽습니다."
        )));
    }
    let columns = first.inputs.len();
    if columns == 0
        || columns > MAX_INPUT_COLUMNS
        || examples.iter().any(|e| e.inputs.len() != columns)
    {
        return Err(WhatIfError::Invalid(
            "빠른 채우기: 입력 열은 1~8개이고 모든 예시가 같아야 합니다.".to_string(),
        ));
    }
    let too_long = |s: &String| s.chars().count() > MAX_CELL_CHARS;
    if examples
        .iter()
        .any(|e| too_long(&e.output) || e.inputs.iter().any(too_long))
    {
        return Err(WhatIfError::Limit(format!(
            "빠른 채우기: 셀 글자는 {MAX_CELL_CHARS}자까지입니다."
        )));
    }
    let cands = candidates(examples, columns);
    let mut search = Search {
        cands: &cands,
        targets: examples
            .iter()
            .map(|e| e.output.chars().collect())
            .collect(),
        nodes: 0,
        best: None,
    };
    if search.targets.iter().any(Vec::is_empty) {
        return Ok(None);
    }
    let mut cursors = vec![0; examples.len()];
    search.go(&mut cursors, &mut Vec::new(), 0.0);
    Ok(search.best.map(|(_, atoms)| Program(atoms)))
}

/// 예시로 규칙을 찾고 `rows`의 각 줄에 적용한다. 규칙이 없거나 줄에 적용되지 않으면 그 자리는 `None`이다.
pub fn fill(
    examples: &[Example],
    rows: &[Vec<String>],
) -> Result<Vec<Option<String>>, WhatIfError> {
    if rows.len() > MAX_ROWS {
        return Err(WhatIfError::Limit(format!(
            "빠른 채우기는 {MAX_ROWS}줄까지 채웁니다."
        )));
    }
    let Some(program) = learn(examples)? else {
        return Ok(vec![None; rows.len()]);
    };
    Ok(rows.iter().map(|inputs| program.apply(inputs)).collect())
}
