//! 선택 영역 중심 UTF-8 바이트 예산 양방향 문맥 창 선택기.
//!
//! 선택된 줄을 우선 보존한 뒤, 남은 바이트 예산(`room`)을 선택 앞(`prefix`)과 뒤(`suffix`)의
//! 전체 크기 비율로 나누고, 줄 경계 반올림 후 남은 여유분은 선택에 가장 가까운 인접 줄부터 다시 채운다.

/// 문맥의 한 줄: 문서 내 인덱스 및 이스케이프를 마친 줄 텍스트.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub index: usize,
    pub text: String,
}

impl Line {
    /// 줄 본문과 구분 줄바꿈(1바이트)의 합산 UTF-8 바이트 수.
    pub fn cost(&self) -> usize {
        self.text.len() + 1
    }
}

pub fn total_cost(lines: &[Line]) -> usize {
    lines
        .iter()
        .fold(0usize, |acc, l| acc.saturating_add(l.cost()))
}

/// 선택 경계(`lines.len()`)에서 위쪽 방향으로 누적 바이트가 `max_bytes` 이하가 되는 최대 접미사를 돌려준다.
pub fn prune_lines_from_top(lines: &[Line], max_bytes: usize) -> &[Line] {
    let mut acc = 0usize;
    let mut start = lines.len();
    for line in lines.iter().rev() {
        let Some(next) = acc.checked_add(line.cost()) else {
            break;
        };
        if next > max_bytes {
            break;
        }
        acc = next;
        start -= 1;
    }
    &lines[start..]
}

/// 선택 경계(`0`)에서 아래쪽 방향으로 누적 바이트가 `max_bytes` 이하가 되는 최대 접두사를 돌려준다.
pub fn prune_lines_from_bottom(lines: &[Line], max_bytes: usize) -> &[Line] {
    let mut acc = 0usize;
    let mut end = 0usize;
    for line in lines {
        let Some(next) = acc.checked_add(line.cost()) else {
            break;
        };
        if next > max_bytes {
            break;
        }
        acc = next;
        end += 1;
    }
    &lines[..end]
}

/// 남은 예산 `room`을 `prefix`와 `suffix` 총량 비율에 따라 배분해 각각 선택 인접 구간을 취하고,
/// 줄 경계 절삭으로 생긴 잔여 바이트를 선택과 가까운 쪽부터 균형 있게 확장한다.
pub fn fit_around<'a>(
    prefix: &'a [Line],
    suffix: &'a [Line],
    room: usize,
) -> (&'a [Line], &'a [Line]) {
    let p_bytes = total_cost(prefix);
    let s_bytes = total_cost(suffix);
    let combined = p_bytes.saturating_add(s_bytes);
    if combined <= room {
        return (prefix, suffix);
    }
    let prefix_share = ((room as u128 * p_bytes as u128) / combined as u128) as usize;
    let suffix_share = room - prefix_share;
    let keep_p = prune_lines_from_top(prefix, prefix_share).len();
    let keep_s = prune_lines_from_bottom(suffix, suffix_share).len();
    expand_from_cursor(prefix, suffix, keep_p, keep_s, room)
}

fn expand_from_cursor<'a>(
    prefix: &'a [Line],
    suffix: &'a [Line],
    kept_before: usize,
    kept_after: usize,
    room: usize,
) -> (&'a [Line], &'a [Line]) {
    let mut head = prefix.len().saturating_sub(kept_before);
    let mut tail = kept_after;
    let used = total_cost(&prefix[head..]).saturating_add(total_cost(&suffix[..tail]));
    let mut slack = room.saturating_sub(used);

    loop {
        let up_cost = head
            .checked_sub(1)
            .map(|idx| prefix[idx].cost())
            .filter(|&c| c <= slack);
        let down_cost = suffix.get(tail).map(Line::cost).filter(|&c| c <= slack);
        match (up_cost, down_cost) {
            (None, None) => break,
            (Some(c), None) => {
                head -= 1;
                slack -= c;
            }
            (None, Some(c)) => {
                slack -= c;
                tail += 1;
            }
            (Some(cu), Some(cd)) => {
                if prefix.len() - head <= tail {
                    head -= 1;
                    slack -= cu;
                } else {
                    slack -= cd;
                    tail += 1;
                }
            }
        }
    }
    (&prefix[head..], &suffix[..tail])
}

/// `lines`(인덱스 오름차순)를 선택 범위 `span` 기준 앞·선택·뒤 세 슬라이스로 분할한다.
pub struct Windowed<'a> {
    pub before: &'a [Line],
    pub selected: &'a [Line],
    pub after: &'a [Line],
}

pub fn partition<'a>(lines: &'a [Line], span: &std::ops::RangeInclusive<usize>) -> Windowed<'a> {
    let first = lines.partition_point(|l| l.index < *span.start());
    let last = lines.partition_point(|l| l.index <= *span.end());
    Windowed {
        before: &lines[..first],
        selected: &lines[first..last],
        after: &lines[last..],
    }
}

/// 선택 범위를 먼저 담고 남은 `budget`으로 앞뒤 문맥을 채운다. 선택만으로 예산을 초과하면 `None`.
pub fn select_window<'a>(
    lines: &'a [Line],
    span: &std::ops::RangeInclusive<usize>,
    budget: usize,
) -> Option<(&'a [Line], &'a [Line], &'a [Line])> {
    let parts = partition(lines, span);
    let room = budget.checked_sub(total_cost(parts.selected))?;
    let (before, after) = fit_around(parts.before, parts.after, room);
    Some((before, parts.selected, after))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(sizes: &[usize]) -> Vec<Line> {
        sizes
            .iter()
            .enumerate()
            .map(|(index, size)| Line {
                index,
                text: "x".repeat(*size - 1),
            })
            .collect()
    }

    #[test]
    fn prune_from_top_drops_the_earliest_lines_first() {
        let l = lines(&[10, 10, 10, 10]);
        assert_eq!(prune_lines_from_top(&l, 25).len(), 2);
        assert_eq!(prune_lines_from_top(&l, 25)[0].index, 2);
        assert_eq!(prune_lines_from_top(&l, 40).len(), 4);
        assert!(prune_lines_from_top(&l, 5).is_empty());
    }

    #[test]
    fn prune_from_bottom_drops_the_latest_lines_first() {
        let l = lines(&[10, 10, 10, 10]);
        let kept = prune_lines_from_bottom(&l, 25);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[1].index, 1);
        assert!(prune_lines_from_bottom(&l, 0).is_empty());
    }

    #[test]
    fn the_excess_is_shared_in_proportion_to_each_side() {
        let before = lines(&[100; 9]);
        let after = lines(&[100; 3]);
        let (b, a) = fit_around(&before, &after, 800);
        assert_eq!((b.len(), a.len()), (6, 2));
        assert_eq!(b[0].index, 3, "the earliest lines go first");
        assert_eq!(a[1].index, 1, "the latest lines go first");
        let (head, tail) = (lines(&[100; 3]), lines(&[100; 3]));
        let (b, a) = fit_around(&head, &tail, 250);
        assert_eq!((b.len(), a.len()), (1, 1));
        assert_eq!(
            (b[0].index, a[0].index),
            (2, 0),
            "the lines nearest to the selection stay"
        );
        let (b, a) = fit_around(&before, &after, 10_000);
        assert_eq!((b.len(), a.len()), (9, 3));
    }

    #[test]
    fn a_selection_over_the_budget_has_no_window() {
        let l = lines(&[100, 100, 100]);
        assert!(select_window(&l, &(1..=1), 99).is_none());
        let (before, selected, after) = select_window(&l, &(1..=1), 250).unwrap();
        assert_eq!(selected.len(), 1);
        assert_eq!(
            before.len() + after.len(),
            1,
            "the left-over room takes back one line"
        );
    }
}
