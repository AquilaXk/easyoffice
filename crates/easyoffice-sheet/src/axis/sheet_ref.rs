//! Workbook sheet rename, deletion, and tab-order 3D formula reference updates.
//!
//! Rewrites formula references using [`super::formula::scan_refs`] cleanly from ECMA-376
//! Part 1 §18.17 quoting and 3D workbook-span boundary semantics:
//! - Renames rewrite matching single-sheet and 3D endpoint prefixes using [`quote_sheet_name`].
//! - Deleting a referenced single sheet emits `#REF!`; deleting one endpoint of a 3D span trims
//!   inward toward the surviving tab boundary (collapsing to single-sheet or `#REF!` when empty).
//! - Moving tabs across a 3D boundary trims out the moved endpoint cleanly.

use super::formula::scan_refs;

/// Describes a workbook sheet lifecycle mutation affecting formula prefixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetChange<'a> {
    /// Renames `from` to `to` (case-insensitive match on `from`).
    Rename { from: &'a str, to: &'a str },
    /// Removes `name` given full workbook `tab_order` (including `name`).
    Delete {
        name: &'a str,
        tab_order: &'a [&'a str],
    },
    /// Moves `moved` sheets from `tab_order` into `new_order`.
    Move {
        moved: &'a [String],
        tab_order: &'a [&'a str],
        new_order: &'a [String],
    },
}

enum SpanResult {
    Keep,
    Removed,
    Replaced { start: String, end: String },
}

impl SpanResult {
    #[inline]
    fn replace_endpoint(start: &str, end: &str, update_start: bool, next_name: &str) -> Self {
        if update_start {
            Self::Replaced {
                start: next_name.to_string(),
                end: end.to_string(),
            }
        } else {
            Self::Replaced {
                start: start.to_string(),
                end: next_name.to_string(),
            }
        }
    }
}

#[inline]
fn sheet_eq(a: &str, b: &str) -> bool {
    if a.is_ascii() && b.is_ascii() {
        return a.eq_ignore_ascii_case(b);
    }
    a.to_lowercase() == b.to_lowercase()
}

#[inline]
fn tab_pos<S: AsRef<str>>(order: &[S], target: &str) -> Option<usize> {
    order
        .iter()
        .position(|entry| sheet_eq(entry.as_ref(), target))
}

fn trim_3d_delete(start: &str, end: &str, gone: &str, tab_order: &[&str]) -> SpanResult {
    let hit_start = sheet_eq(start, gone);
    let hit_end = sheet_eq(end, gone);
    if !hit_start && !hit_end {
        return SpanResult::Keep;
    }
    let (Some(i_start), Some(i_end)) = (tab_pos(tab_order, start), tab_pos(tab_order, end)) else {
        return SpanResult::Removed;
    };
    if i_start == i_end {
        return SpanResult::Removed;
    }
    let next_idx = if (hit_start && i_start < i_end) || (!hit_start && i_end < i_start) {
        if hit_start {
            i_start + 1
        } else {
            i_end + 1
        }
    } else if hit_start {
        i_start - 1
    } else {
        i_end - 1
    };
    SpanResult::replace_endpoint(start, end, hit_start, tab_order[next_idx])
}

fn trim_3d_move(
    start: &str,
    end: &str,
    moved: &[String],
    before: &[&str],
    after: &[String],
) -> SpanResult {
    let is_moved = |name: &str| moved.iter().any(|m| sheet_eq(m, name));
    let hit_start = is_moved(start);
    if hit_start == is_moved(end) {
        return SpanResult::Keep;
    }
    if before.len() != after.len() {
        return SpanResult::Removed;
    }
    let (moving, anchor) = if hit_start {
        (start, end)
    } else {
        (end, start)
    };
    let (Some(m_old), Some(a_old), Some(m_new), Some(a_new)) = (
        tab_pos(before, moving),
        tab_pos(before, anchor),
        tab_pos(after, moving),
        tab_pos(after, anchor),
    ) else {
        return SpanResult::Removed;
    };
    if (m_old < a_old) == (m_new < a_new) {
        return SpanResult::Keep;
    }
    let replacement = if m_old < a_old {
        (m_old + 1..a_old).find(|&idx| !is_moved(before[idx]))
    } else {
        (a_old + 1..m_old).rev().find(|&idx| !is_moved(before[idx]))
    }
    .map_or(anchor, |idx| before[idx]);

    SpanResult::replace_endpoint(start, end, hit_start, replacement)
}

/// Formats `name` for formula prefixes, quoting with doubled apostrophes when required by
/// ECMA-376 §18.17 identifier rules.
pub fn quote_sheet_name(name: &str) -> String {
    if easyoffice_formats::sheet_name_needs_quotes(name) {
        format!("'{}'", name.replace('\'', "''"))
    } else {
        name.to_string()
    }
}

fn quote_sheet_span(start: &str, end: &str) -> String {
    if !easyoffice_formats::sheet_name_needs_quotes(start)
        && !easyoffice_formats::sheet_name_needs_quotes(end)
    {
        format!("{start}:{end}")
    } else {
        format!(
            "'{}:{}'",
            start.replace('\'', "''"),
            end.replace('\'', "''")
        )
    }
}

/// Rewrites sheet prefixes inside formula `text` for `change`, returning `None` if unchanged.
pub fn rewrite_sheet_names(text: &str, change: SheetChange<'_>) -> Option<String> {
    scan_refs(text, |site| {
        if let Some(whole) = site.quoted_whole.as_deref() {
            match change {
                SheetChange::Rename { from, to } if from.contains(':') && sheet_eq(whole, from) => {
                    let quoted = quote_sheet_name(to);
                    let mut out = quoted.clone();
                    out.push('!');
                    if let Some(unit) = &site.unit {
                        unit.write_with_tail_prefix(text, &mut out, Some(&quoted));
                    }
                    return Some(out);
                }
                SheetChange::Delete { name, .. }
                    if name.contains(':') && sheet_eq(whole, name) && site.unit.is_some() =>
                {
                    return Some("#REF!".to_string());
                }
                _ => {}
            }
        }

        let start = site.sheet.as_deref()?;
        if let Some(end) = site.end_sheet.as_deref() {
            return match change {
                SheetChange::Rename { from, to }
                    if sheet_eq(start, from) || sheet_eq(end, from) =>
                {
                    let next_s = if sheet_eq(start, from) { to } else { start };
                    let next_e = if sheet_eq(end, from) { to } else { end };
                    let mut out = quote_sheet_span(next_s, next_e);
                    out.push('!');
                    if let Some(unit) = &site.unit {
                        out.push_str(&text[site.unit_start()..unit.end()]);
                    }
                    Some(out)
                }
                SheetChange::Delete { .. } | SheetChange::Move { .. } => {
                    let unit = site.unit.as_ref()?;
                    let outcome = match change {
                        SheetChange::Delete { name, tab_order } => {
                            trim_3d_delete(start, end, name, tab_order)
                        }
                        SheetChange::Move {
                            moved,
                            tab_order,
                            new_order,
                        } => trim_3d_move(start, end, moved, tab_order, new_order),
                        SheetChange::Rename { .. } => unreachable!(),
                    };
                    let mut out = match outcome {
                        SpanResult::Keep => return None,
                        SpanResult::Removed => return Some("#REF!".to_string()),
                        SpanResult::Replaced { start, end } if sheet_eq(&start, &end) => {
                            quote_sheet_name(&start)
                        }
                        SpanResult::Replaced { start, end } => quote_sheet_span(&start, &end),
                    };
                    out.push('!');
                    out.push_str(&text[site.unit_start()..unit.end()]);
                    Some(out)
                }
                _ => None,
            };
        }

        match change {
            SheetChange::Rename { from, to } if sheet_eq(start, from) => {
                let quoted = quote_sheet_name(to);
                let mut out = quoted.clone();
                out.push('!');
                if let Some(unit) = &site.unit {
                    unit.write_with_tail_prefix(text, &mut out, Some(&quoted));
                }
                Some(out)
            }
            SheetChange::Delete { name, .. } if sheet_eq(start, name) && site.unit.is_some() => {
                Some("#REF!".to_string())
            }
            _ => None,
        }
    })
}
