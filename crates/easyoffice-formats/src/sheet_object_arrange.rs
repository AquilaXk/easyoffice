//! Sheet floating object arrangement metadata (`PD-468`): cross-kind Z-order across charts,
//! pictures, and shapes; visibility (`hidden`), rotation/flip transforms, shape gradient fills,
//! and bounded object grouping with fail-closed resource budgets.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::{EasyOfficeError, SheetStyling};

pub const MAX_OBJECT_ARRANGE_ENTRIES: usize = 256;
pub const MAX_OBJECT_GROUPS_PER_SHEET: usize = 64;
pub const MAX_OBJECT_GROUP_MEMBERS: usize = 64;
pub const MAX_OBJECT_GROUP_DEPTH: usize = 8;
pub const MAX_OBJECT_ID_BYTES: usize = 256;

/// Linear two-stop gradient fill for a worksheet floating shape (`ECMA-376 §20.1.8.33 <a:gradFill>`,
/// OASIS ODF 1.3 `<draw:gradient>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SheetShapeGradient {
    pub from_rgb: u32,
    pub to_rgb: u32,
    /// Clockwise linear gradient angle in degrees (`0..360`).
    pub angle_deg: u16,
}

impl SheetShapeGradient {
    #[inline]
    pub const fn within_bounds(self) -> bool {
        self.from_rgb <= 0xFF_FFFF && self.to_rgb <= 0xFF_FFFF && self.angle_deg < 360
    }
}

/// Rotation and mirror state for a worksheet floating shape or picture (`<a:xfrm>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SheetObjectTransform {
    /// Clockwise rotation in degrees (`0..360`).
    pub rot_deg: u16,
    pub flip_h: bool,
    pub flip_v: bool,
}

impl SheetObjectTransform {
    #[inline]
    pub const fn is_identity(self) -> bool {
        self.rot_deg == 0 && !self.flip_h && !self.flip_v
    }

    #[inline]
    pub const fn within_bounds(self) -> bool {
        self.rot_deg < 360
    }

    #[inline]
    pub fn from_ooxml_rot(rot_60000: i64, flip_h: bool, flip_v: bool) -> Self {
        let deg = ((rot_60000.div_euclid(60_000)) % 360 + 360) % 360;
        Self {
            rot_deg: deg as u16,
            flip_h,
            flip_v,
        }
    }
}

/// Named group of floating sheet objects (member IDs may name shapes, pictures, charts, or nested groups).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetObjectGroup {
    pub id: String,
    pub members: Vec<String>,
}

/// Per-sheet arrangement state unifying charts, floating pictures, and floating shapes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SheetObjectArrange {
    /// Back-to-front draw order of object IDs (first = backmost, last = frontmost).
    pub order: Vec<String>,
    /// Object IDs hidden via Selection Pane (`cNvPr@hidden="1"` / `draw:display="none"`).
    pub hidden_ids: Vec<String>,
    /// Rotation/flip transforms keyed by object ID (applies to shapes and pictures).
    pub transforms: BTreeMap<String, SheetObjectTransform>,
    /// Logical object groups (`<xdr:grpSp>` / `<draw:g>`).
    pub groups: Vec<SheetObjectGroup>,
}

impl SheetObjectArrange {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
            && self.hidden_ids.is_empty()
            && self.transforms.is_empty()
            && self.groups.is_empty()
    }

    #[inline]
    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden_ids.iter().any(|h| h == id)
    }

    #[inline]
    pub fn transform_of(&self, id: &str) -> SheetObjectTransform {
        self.transforms.get(id).copied().unwrap_or_default()
    }

    /// Validates all counts, ID lengths, rotation ranges, and group nesting/cycles fail-closed.
    pub fn validate(&self) -> Result<(), EasyOfficeError> {
        if self.order.len() > MAX_OBJECT_ARRANGE_ENTRIES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "시트 개체 순서 항목 수({})가 허용 상한({MAX_OBJECT_ARRANGE_ENTRIES})을 초과했습니다.",
                self.order.len()
            )));
        }
        if self.hidden_ids.len() > MAX_OBJECT_ARRANGE_ENTRIES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "시트 숨김 개체 수({})가 허용 상한({MAX_OBJECT_ARRANGE_ENTRIES})을 초과했습니다.",
                self.hidden_ids.len()
            )));
        }
        if self.transforms.len() > MAX_OBJECT_ARRANGE_ENTRIES {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "시트 개체 변형 수({})가 허용 상한({MAX_OBJECT_ARRANGE_ENTRIES})을 초과했습니다.",
                self.transforms.len()
            )));
        }
        if self.groups.len() > MAX_OBJECT_GROUPS_PER_SHEET {
            return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                "시트 개체 그룹 수({})가 허용 상한({MAX_OBJECT_GROUPS_PER_SHEET})을 초과했습니다.",
                self.groups.len()
            )));
        }
        for id in self
            .order
            .iter()
            .chain(self.hidden_ids.iter())
            .chain(self.transforms.keys())
        {
            check_object_id(id)?;
        }
        for (&_, &tf) in &self.transforms {
            if !tf.within_bounds() {
                return Err(EasyOfficeError::InvalidArgument(
                    "시트 개체 회전 각도가 허용 범위(0..360)를 벗어났습니다.".to_string(),
                ));
            }
        }
        let mut by_id: HashMap<&str, &[String]> = HashMap::with_capacity(self.groups.len());
        let mut parent_of: HashSet<&str> = HashSet::new();
        for g in &self.groups {
            check_object_id(&g.id)?;
            if g.members.len() > MAX_OBJECT_GROUP_MEMBERS {
                return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
                    "개체 그룹 '{}'의 구성원 수({})가 허용 상한({MAX_OBJECT_GROUP_MEMBERS})을 초과했습니다.",
                    g.id,
                    g.members.len()
                )));
            }
            let mut local_seen: HashSet<&str> = HashSet::with_capacity(g.members.len());
            for m in &g.members {
                check_object_id(m)?;
                if !local_seen.insert(m.as_str()) {
                    return Err(EasyOfficeError::InvalidArgument(format!(
                        "개체 그룹 '{}'에 중복 구성원 '{}'이 있습니다.",
                        g.id, m
                    )));
                }
                if !parent_of.insert(m.as_str()) {
                    return Err(EasyOfficeError::InvalidArgument(format!(
                        "개체 '{}'이 둘 이상의 그룹에 중복 소속되어 있습니다.",
                        m
                    )));
                }
            }
            if by_id.insert(g.id.as_str(), &g.members).is_some() {
                return Err(EasyOfficeError::InvalidArgument(format!(
                    "중복된 개체 그룹 id '{}'입니다.",
                    g.id
                )));
            }
        }
        let mut visiting = HashSet::new();
        for g in &self.groups {
            visiting.clear();
            check_group_depth(g.id.as_str(), &by_id, &mut visiting, 1)?;
        }
        Ok(())
    }
}

fn check_object_id(id: &str) -> Result<(), EasyOfficeError> {
    if id.trim().is_empty() {
        return Err(EasyOfficeError::InvalidArgument(
            "시트 개체 id가 비어 있습니다.".to_string(),
        ));
    }
    if id.len() > MAX_OBJECT_ID_BYTES {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "시트 개체 id 길이가 허용 상한({MAX_OBJECT_ID_BYTES}바이트)을 초과했습니다."
        )));
    }
    Ok(())
}

fn check_group_depth<'a>(
    gid: &'a str,
    by_id: &HashMap<&'a str, &'a [String]>,
    visiting: &mut HashSet<&'a str>,
    depth: usize,
) -> Result<(), EasyOfficeError> {
    if depth > MAX_OBJECT_GROUP_DEPTH {
        return Err(EasyOfficeError::ResourceBudgetExceeded(format!(
            "시트 개체 그룹 중첩 깊이가 허용 상한({MAX_OBJECT_GROUP_DEPTH})을 초과했습니다."
        )));
    }
    if !visiting.insert(gid) {
        return Err(EasyOfficeError::InvalidArgument(format!(
            "시트 개체 그룹 '{}'에 순환 참조가 있습니다.",
            gid
        )));
    }
    if let Some(members) = by_id.get(gid) {
        for m in *members {
            if by_id.contains_key(m.as_str()) {
                check_group_depth(m.as_str(), by_id, visiting, depth + 1)?;
            }
        }
    }
    visiting.remove(gid);
    Ok(())
}

/// Validates workbook-wide arrangement metadata fail-closed.
pub fn validate_workbook_object_arrange(stylings: &[SheetStyling]) -> Result<(), EasyOfficeError> {
    for st in stylings {
        st.object_arrange.validate()?;
    }
    Ok(())
}
