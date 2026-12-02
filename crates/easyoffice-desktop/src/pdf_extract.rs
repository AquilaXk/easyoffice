//! Cleanroom PDF page and object graph copier built directly on the workspace PDF syntax
//! reader and PDF writer crate (ISO 32000-1 §7.3, §7.7.3.4, §8.10.2). Replaces the vendored
//! copier while keeping deduplication of shared objects, inherited page `/Resources` resolution,
//! `/OC` optional-content preservation, and fail-closed traversal bounds.

use flate2::write::ZlibEncoder;
use flate2::Compression;
use hayro_syntax::object::dict::keys::{
    DECODE_PARMS, DP, F, FILTER, GROUP, LENGTH, PARENT, RESOURCES,
};
use hayro_syntax::object::{Array, Dict, MaybeRef, ObjRef, Object, Stream};
use hayro_syntax::{Filter as SynFilter, Pdf as ReadPdf};
use pdf_writer::{
    Chunk, Dict as WriteDict, Filter as WriteFilter, Finish, Name, Null, Obj, Rect, Ref, Str,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt;
use std::io::Write;

/// Upper bound on total indirect objects copied in one [`extract`] invocation.
const MAX_EXTRACTED_OBJECTS: usize = 250_000;
/// Upper bound on direct container (`Dict` / `Array`) nesting depth inside a single object.
const MAX_INLINE_DEPTH: usize = 256;
/// Upper bound on items inside a single direct `Dict` or `Array`.
const MAX_INLINE_ITEMS: usize = 65_536;
/// Upper bound on page `/Parent` hops when searching for inherited `/Resources`.
const MAX_PARENT_CHAIN: usize = 64;
/// Upper bound on stream byte length (`i32::MAX`-safe and capped at 256 MiB).
const MAX_STREAM_BYTES: usize = 256 * 1024 * 1024;

/// What to copy out of a parsed source PDF into a standalone [`Chunk`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtractionQuery {
    /// Convert 0-based page `page_idx` into a Form XObject stream.
    XObject(usize),
    /// Copy the indirect object identified by `obj_ref` and everything it reaches.
    Object(ObjRef),
}

impl ExtractionQuery {
    /// Requests that page `page_idx` (0-based) be encapsulated as a Form XObject.
    pub fn new_xobject(page_idx: usize) -> Self {
        Self::XObject(page_idx)
    }

    /// Requests that indirect object `obj_ref` and its transitive dependencies be copied.
    pub fn new_object(obj_ref: ObjRef) -> Self {
        Self::Object(obj_ref)
    }
}

/// Reason a single extraction query or the overall copy failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtractionError {
    InvalidPageIndex,
    MissingObject,
    BudgetExceeded,
}

impl fmt::Display for ExtractionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPageIndex => write!(f, "PDF 쪽 번호가 범위를 벗어났습니다."),
            Self::MissingObject => write!(f, "참조된 PDF 간접 객체를 찾을 수 없습니다."),
            Self::BudgetExceeded => write!(f, "PDF 객체 복사 한도를 초과했습니다."),
        }
    }
}

/// Output of [`extract`]: indirect object chunk plus per-query root references in input order.
pub struct ExtractionResult {
    pub chunk: Chunk,
    pub root_refs: Vec<Result<Ref, ExtractionError>>,
}

struct CopyContext<'a, F> {
    pdf: &'a ReadPdf,
    alloc_ref: F,
    seen: HashMap<ObjRef, Option<Ref>>,
    queue: VecDeque<(Ref, Object<'a>)>,
    copied_count: usize,
    max_objects: usize,
    max_depth: usize,
}

impl<'a, F: FnMut() -> Ref> CopyContext<'a, F> {
    fn new(pdf: &'a ReadPdf, alloc_ref: F) -> Self {
        Self {
            pdf,
            alloc_ref,
            seen: HashMap::new(),
            queue: VecDeque::new(),
            copied_count: 0,
            max_objects: MAX_EXTRACTED_OBJECTS,
            max_depth: MAX_INLINE_DEPTH,
        }
    }

    /// Maps a source indirect reference to its destination `Ref`, scheduling the referenced object
    /// for copy if unseen. Missing targets are memoized as `None` so callers emit `null`.
    fn map_or_enqueue(&mut self, obj_ref: ObjRef) -> Result<Option<Ref>, ExtractionError> {
        if let Some(&cached) = self.seen.get(&obj_ref) {
            return Ok(cached);
        }
        let Some(target) = self.pdf.xref().get::<Object<'a>>(obj_ref.into()) else {
            self.seen.insert(obj_ref, None);
            return Ok(None);
        };
        if self.copied_count >= self.max_objects {
            return Err(ExtractionError::BudgetExceeded);
        }
        self.copied_count += 1;
        let dest = (self.alloc_ref)();
        self.seen.insert(obj_ref, Some(dest));
        self.queue.push_back((dest, target));
        Ok(Some(dest))
    }

    fn alloc_root(&mut self) -> Result<Ref, ExtractionError> {
        if self.copied_count >= self.max_objects {
            return Err(ExtractionError::BudgetExceeded);
        }
        self.copied_count += 1;
        Ok((self.alloc_ref)())
    }

    fn write_maybe_ref(
        &mut self,
        out: Obj<'_>,
        val: &MaybeRef<Object<'a>>,
        depth: usize,
    ) -> Result<(), ExtractionError> {
        match val {
            MaybeRef::Ref(r) => match self.map_or_enqueue(*r)? {
                Some(dest) => {
                    out.primitive(dest);
                    Ok(())
                }
                None => {
                    out.primitive(Null);
                    Ok(())
                }
            },
            MaybeRef::NotRef(inner) => self.write_direct_object(out, inner, depth),
        }
    }

    fn write_direct_object(
        &mut self,
        out: Obj<'_>,
        obj: &Object<'a>,
        depth: usize,
    ) -> Result<(), ExtractionError> {
        if depth > self.max_depth {
            return Err(ExtractionError::BudgetExceeded);
        }
        match obj {
            Object::Null(_) | Object::Stream(_) => {
                out.primitive(Null);
                Ok(())
            }
            Object::Boolean(b) => {
                out.primitive(*b);
                Ok(())
            }
            Object::Number(n) => {
                let f = n.as_f64();
                if f.fract() == 0.0 && f >= f64::from(i32::MIN) && f <= f64::from(i32::MAX) {
                    #[allow(
                        clippy::cast_possible_truncation,
                        reason = "checked PDF numeric and coordinate conversion to i32/f32"
                    )]
                    out.primitive(f as i32);
                } else {
                    #[allow(
                        clippy::cast_possible_truncation,
                        reason = "checked PDF numeric and coordinate conversion to i32/f32"
                    )]
                    let f32_val = f as f32;
                    if f32_val.is_finite() {
                        out.primitive(f32_val);
                    } else {
                        out.primitive(Null);
                    }
                }
                Ok(())
            }
            Object::String(s) => {
                out.primitive(Str(s.as_bytes()));
                Ok(())
            }
            Object::Name(n) => {
                out.primitive(Name(n.as_ref()));
                Ok(())
            }
            Object::Array(arr) => {
                let mut writer = out.array();
                let mut count = 0usize;
                for item in arr.raw_iter() {
                    count += 1;
                    if count > MAX_INLINE_ITEMS {
                        return Err(ExtractionError::BudgetExceeded);
                    }
                    self.write_maybe_ref(writer.push(), &item, depth + 1)?;
                }
                Ok(())
            }
            Object::Dict(dict) => {
                let mut writer = out.dict();
                self.copy_dict_entries(&mut writer, dict, depth + 1, false, false)
            }
        }
    }

    fn copy_dict_entries(
        &mut self,
        writer: &mut WriteDict<'_>,
        dict: &Dict<'a>,
        depth: usize,
        is_stream: bool,
        strip_leading_crypt: bool,
    ) -> Result<(), ExtractionError> {
        let strip_all_filters = strip_leading_crypt
            && is_stream
            && dict
                .get_raw::<Array<'_>>(F)
                .or_else(|| dict.get_raw::<Array<'_>>(FILTER))
                .is_none();

        let mut entry_count = 0usize;
        for (key, value) in dict.entries() {
            entry_count += 1;
            if entry_count > MAX_INLINE_ITEMS {
                return Err(ExtractionError::BudgetExceeded);
            }
            let k = key.as_ref();
            if is_stream && k == LENGTH {
                continue;
            }
            if strip_all_filters && (k == FILTER || k == F || k == DECODE_PARMS || k == DP) {
                continue;
            }
            if strip_leading_crypt && is_stream && (k == FILTER || k == F) {
                if let MaybeRef::NotRef(Object::Array(arr)) = &value {
                    self.write_tail_array(writer.insert(Name(k)), arr, depth + 1)?;
                    continue;
                }
            }
            if strip_leading_crypt && is_stream && (k == DECODE_PARMS || k == DP) {
                if let MaybeRef::NotRef(Object::Array(arr)) = &value {
                    self.write_tail_array(writer.insert(Name(k)), arr, depth + 1)?;
                    continue;
                }
            }
            self.write_maybe_ref(writer.insert(Name(k)), &value, depth + 1)?;
        }
        Ok(())
    }

    fn write_tail_array(
        &mut self,
        out: Obj<'_>,
        arr: &Array<'a>,
        depth: usize,
    ) -> Result<(), ExtractionError> {
        if depth > self.max_depth {
            return Err(ExtractionError::BudgetExceeded);
        }
        let mut writer = out.array();
        let mut count = 0usize;
        for item in arr.raw_iter().skip(1) {
            count += 1;
            if count > MAX_INLINE_ITEMS {
                return Err(ExtractionError::BudgetExceeded);
            }
            self.write_maybe_ref(writer.push(), &item, depth + 1)?;
        }
        Ok(())
    }

    fn write_indirect_object(
        &mut self,
        chunk: &mut Chunk,
        dest: Ref,
        obj: &Object<'a>,
    ) -> Result<(), ExtractionError> {
        match obj {
            Object::Stream(stream) => self.write_stream_object(chunk, dest, stream),
            other => self.write_direct_object(chunk.indirect(dest), other, 0),
        }
    }

    fn write_stream_object(
        &mut self,
        chunk: &mut Chunk,
        dest: Ref,
        stream: &Stream<'a>,
    ) -> Result<(), ExtractionError> {
        let raw = stream.raw_data();
        if raw.len() > MAX_STREAM_BYTES || i32::try_from(raw.len()).is_err() {
            return Err(ExtractionError::BudgetExceeded);
        }
        let strip_crypt = stream.filters().first() == Some(&SynFilter::Crypt);
        let mut writer = chunk.stream(dest, &raw);
        self.copy_dict_entries(&mut writer, stream.dict(), 0, true, strip_crypt)
    }

    fn extract_page_xobject(
        &mut self,
        chunk: &mut Chunk,
        page_idx: usize,
    ) -> Result<Ref, ExtractionError> {
        let Some(page) = self.pdf.pages().get(page_idx) else {
            return Err(ExtractionError::InvalidPageIndex);
        };
        let raw_content = page.page_stream().unwrap_or(&[]);
        if raw_content.len() > MAX_STREAM_BYTES {
            return Err(ExtractionError::BudgetExceeded);
        }
        let compressed = if raw_content.is_empty() {
            Vec::new()
        } else {
            let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
            if enc.write_all(raw_content).is_err() {
                return Err(ExtractionError::BudgetExceeded);
            }
            let out = enc.finish().map_err(|_| ExtractionError::BudgetExceeded)?;
            if out.len() > MAX_STREAM_BYTES || i32::try_from(out.len()).is_err() {
                return Err(ExtractionError::BudgetExceeded);
            }
            out
        };

        let crop = page.intersected_crop_box();
        #[allow(
            clippy::cast_possible_truncation,
            reason = "checked PDF numeric and coordinate conversion to i32/f32"
        )]
        let bbox = Rect::new(
            crop.x0 as f32,
            crop.y0 as f32,
            crop.x1 as f32,
            crop.y1 as f32,
        );
        let baked = page.initial_transform(false).as_coeffs();
        #[allow(
            clippy::cast_possible_truncation,
            reason = "checked PDF numeric and coordinate conversion to i32/f32"
        )]
        let matrix = [
            baked[0] as f32,
            baked[1] as f32,
            baked[2] as f32,
            baked[3] as f32,
            baked[4] as f32,
            baked[5] as f32,
        ];
        if !bbox.x1.is_finite()
            || !bbox.y1.is_finite()
            || !bbox.x2.is_finite()
            || !bbox.y2.is_finite()
            || !matrix.iter().all(|v| v.is_finite())
        {
            return Err(ExtractionError::BudgetExceeded);
        }

        let res_src = find_page_resources(self.pdf, page.raw());
        let res_ref_or_inline = match res_src {
            Some(MaybeRef::Ref(r)) => Some(Err(self.map_or_enqueue(r)?)),
            Some(MaybeRef::NotRef(dict)) => Some(Ok(dict)),
            None => None,
        };
        let group_ref_or_inline = match page.raw().get_raw::<Dict<'a>>(GROUP) {
            Some(MaybeRef::Ref(r)) => Some(Err(self.map_or_enqueue(r)?)),
            Some(MaybeRef::NotRef(dict)) => Some(Ok(dict)),
            None => None,
        };

        let form_ref = self.alloc_root()?;
        let mut form = chunk.form_xobject(form_ref, &compressed);
        if !compressed.is_empty() {
            form.filter(WriteFilter::FlateDecode);
        }
        form.bbox(bbox);
        form.matrix(matrix);
        match res_ref_or_inline {
            Some(Err(Some(r))) => {
                form.pair(Name(RESOURCES), r);
            }
            Some(Err(None)) | None => {
                form.resources();
            }
            Some(Ok(dict)) => {
                let mut res_dict = form.insert(Name(RESOURCES)).dict();
                self.copy_dict_entries(&mut res_dict, &dict, 1, false, false)?;
            }
        }
        match group_ref_or_inline {
            Some(Err(Some(r))) => {
                form.pair(Name(GROUP), r);
            }
            Some(Ok(dict)) => {
                let mut grp_dict = form.insert(Name(GROUP)).dict();
                self.copy_dict_entries(&mut grp_dict, &dict, 1, false, false)?;
            }
            Some(Err(None)) | None => {}
        }
        form.finish();
        Ok(form_ref)
    }

    fn drain_queue(&mut self, chunk: &mut Chunk) -> Result<(), ExtractionError> {
        while let Some((dest, obj)) = self.queue.pop_front() {
            self.write_indirect_object(chunk, dest, &obj)?;
        }
        Ok(())
    }
}

fn find_page_resources<'a>(pdf: &'a ReadPdf, page_dict: &Dict<'a>) -> Option<MaybeRef<Dict<'a>>> {
    if let Some(res) = page_dict.get_raw::<Dict<'a>>(RESOURCES) {
        return Some(res);
    }
    let mut visited = HashSet::new();
    let mut cur = page_dict.clone();
    for _ in 0..MAX_PARENT_CHAIN {
        let parent_ref = cur.get_ref(PARENT)?;
        let parent_id = parent_ref.into();
        if !visited.insert(parent_id) {
            return None;
        }
        let parent_dict = pdf.xref().get::<Dict<'a>>(parent_id)?;
        if let Some(res) = parent_dict.get_raw::<Dict<'a>>(RESOURCES) {
            return Some(res);
        }
        cur = parent_dict;
    }
    None
}

/// Copies all requested pages (as Form XObjects) and indirect objects from `pdf` into one
/// deduplicated [`Chunk`], allocating destination `Ref` values with `alloc_ref`.
pub fn extract(
    pdf: &ReadPdf,
    alloc_ref: impl FnMut() -> Ref,
    queries: &[ExtractionQuery],
) -> Result<ExtractionResult, ExtractionError> {
    let mut ctx = CopyContext::new(pdf, alloc_ref);
    let mut chunk = Chunk::new();
    let mut root_refs = Vec::with_capacity(queries.len());
    for &query in queries {
        let outcome = match query {
            ExtractionQuery::XObject(page_idx) => ctx.extract_page_xobject(&mut chunk, page_idx),
            ExtractionQuery::Object(obj_ref) => match ctx.map_or_enqueue(obj_ref)? {
                Some(r) => Ok(r),
                None => Err(ExtractionError::MissingObject),
            },
        };
        match outcome {
            Ok(r) => root_refs.push(Ok(r)),
            Err(ExtractionError::BudgetExceeded) => return Err(ExtractionError::BudgetExceeded),
            Err(other) => root_refs.push(Err(other)),
        }
    }
    ctx.drain_queue(&mut chunk)?;
    Ok(ExtractionResult { chunk, root_refs })
}

#[cfg(test)]
mod tests {
    use super::*;
    use hayro_syntax::object::ObjectIdentifier;
    use pdf_writer::{Content, Finish, Pdf, Ref as WRef};
    use std::sync::Arc;

    fn build_two_page_shared_font_pdf() -> Vec<u8> {
        let mut pdf = Pdf::new();
        let catalog = WRef::new(1);
        let pages = WRef::new(2);
        let res = WRef::new(3);
        let ocg = WRef::new(4);
        let page0 = WRef::new(5);
        let page1 = WRef::new(6);
        let c0 = WRef::new(7);
        let c1 = WRef::new(8);

        pdf.catalog(catalog).pages(pages);
        let mut pages_w = pdf.pages(pages);
        pages_w.kids([page0, page1]).count(2);
        pages_w.insert(Name(b"Resources")).primitive(res);
        pages_w.finish();

        {
            let mut r = pdf.indirect(res).dict();
            let mut props = r.insert(Name(b"Properties")).dict();
            props.pair(Name(b"L1"), ocg);
            props.finish();
        }
        {
            let mut layer = pdf.indirect(ocg).dict();
            layer.pair(Name(b"Type"), Name(b"OCG"));
            layer.pair(Name(b"Name"), pdf_writer::Str(b"LayerA"));
        }

        let mut content = Content::new();
        content
            .save_state()
            .rect(0.0, 0.0, 20.0, 20.0)
            .fill_nonzero()
            .restore_state();
        let bytes = content.finish();
        pdf.stream(c0, &bytes);
        pdf.stream(c1, &bytes);

        pdf.page(page0)
            .parent(pages)
            .media_box(Rect::new(0.0, 0.0, 100.0, 200.0))
            .contents(c0);
        pdf.page(page1)
            .parent(pages)
            .media_box(Rect::new(0.0, 0.0, 100.0, 200.0))
            .contents(c1);
        pdf.finish()
    }

    #[test]
    fn extract_deduplicates_shared_resources_and_handles_missing_and_dangling_refs() {
        let src = Arc::new(build_two_page_shared_font_pdf());
        let pdf = ReadPdf::new(src).unwrap();
        let mut next = Ref::new(10);
        let result = extract(
            &pdf,
            || next.bump(),
            &[
                ExtractionQuery::new_xobject(0),
                ExtractionQuery::new_xobject(1),
                ExtractionQuery::new_object(ObjRef::new(4, 0)),
                ExtractionQuery::new_object(ObjRef::new(999, 0)),
                ExtractionQuery::new_xobject(99),
            ],
        )
        .unwrap();

        assert!(result.root_refs[0].is_ok());
        assert!(result.root_refs[1].is_ok());
        assert!(result.root_refs[2].is_ok());
        assert_eq!(result.root_refs[3], Err(ExtractionError::MissingObject));
        assert_eq!(result.root_refs[4], Err(ExtractionError::InvalidPageIndex));

        let form0 = result.root_refs[0].unwrap();
        let form1 = result.root_refs[1].unwrap();
        let copied_ocg = result.root_refs[2].unwrap();

        let mut out = Pdf::new();
        out.extend(&result.chunk);
        let cat = next.bump();
        let pg_tree = next.bump();
        let pg = next.bump();
        let cs = next.bump();
        out.catalog(cat).pages(pg_tree);
        out.pages(pg_tree).kids([pg]).count(1);
        let mut content = Content::new();
        content.x_object(Name(b"F0")).x_object(Name(b"F1"));
        out.stream(cs, &content.finish());
        let mut p = out.page(pg);
        p.parent(pg_tree)
            .media_box(Rect::new(0.0, 0.0, 100.0, 200.0))
            .contents(cs);
        p.resources()
            .x_objects()
            .pair(Name(b"F0"), form0)
            .pair(Name(b"F1"), form1);
        p.finish();

        let reparsed = ReadPdf::new(Arc::new(out.finish())).unwrap();
        let d0 = reparsed
            .xref()
            .get::<Stream<'_>>(ObjectIdentifier::new(form0.get() as u32, 0))
            .unwrap();
        let d1 = reparsed
            .xref()
            .get::<Stream<'_>>(ObjectIdentifier::new(form1.get() as u32, 0))
            .unwrap();
        let res0 = d0.dict().get_ref(RESOURCES).unwrap();
        let res1 = d1.dict().get_ref(RESOURCES).unwrap();
        assert_eq!(res0, res1, "inherited /Resources must be copied once");
        let copied_ocg_ref = reparsed
            .xref()
            .get::<Dict<'_>>(res0.into())
            .unwrap()
            .get::<Dict<'_>>(b"Properties")
            .unwrap()
            .get_ref(b"L1")
            .unwrap();
        assert_eq!(copied_ocg_ref.obj_number, copied_ocg.get() as u32);
    }

    #[test]
    fn extract_refuses_object_budget_exhaustion_fail_closed() {
        let src = Arc::new(build_two_page_shared_font_pdf());
        let pdf = ReadPdf::new(src).unwrap();
        let mut next = Ref::new(1);
        let mut ctx = CopyContext::new(&pdf, || next.bump());
        ctx.max_objects = 1;
        let mut chunk = Chunk::new();
        let err = ctx.extract_page_xobject(&mut chunk, 0).unwrap_err();
        assert_eq!(err, ExtractionError::BudgetExceeded);
    }

    #[test]
    fn extract_rejects_oversized_inline_array_fail_closed() {
        let mut pdf = Pdf::new();
        let cat = Ref::new(1);
        let pg_tree = Ref::new(2);
        let pg = Ref::new(3);
        let big_arr_ref = Ref::new(4);
        let cs = Ref::new(5);
        pdf.catalog(cat).pages(pg_tree);
        pdf.pages(pg_tree).kids([pg]).count(1);
        let mut arr = pdf.indirect(big_arr_ref).array();
        for i in 0..=(MAX_INLINE_ITEMS as i32) {
            arr.item(i);
        }
        arr.finish();
        pdf.stream(cs, b"q Q");
        let mut p = pdf.page(pg);
        p.parent(pg_tree)
            .media_box(Rect::new(0.0, 0.0, 100.0, 100.0))
            .contents(cs);
        p.finish();
        let src = Arc::new(pdf.finish());
        let parsed = ReadPdf::new(src).unwrap();
        let mut next = Ref::new(10);
        let err = match extract(
            &parsed,
            || next.bump(),
            &[ExtractionQuery::new_object(ObjRef::new(4, 0))],
        ) {
            Ok(_) => panic!("oversized inline array must fail closed"),
            Err(e) => e,
        };
        assert_eq!(err, ExtractionError::BudgetExceeded);
    }
}
