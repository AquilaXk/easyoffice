//! The fields of the body that make a block of paragraphs or a mark of the text (PD-451): the field of a table of figures
//! (`TOC \c "label"`) or of an index (`INDEX`) wraps the paragraphs between its `begin` and its `end`, and an index entry
//! (`XE`) is a field that shows nothing. The reader keeps no instruction as text: a block holds the typed source of
//! `rich_toc_source.rs`, a mark holds its checked instruction, and every bound is checked before anything is kept.

use super::styles::ParaState;
use super::DocxWalker;
use crate::rich_toc_source::{parse_block_instruction, RichTocSource};
use crate::rich_word_features::{field_code_verb, safe_field_code, MAX_INDEX_MARKS};
use crate::{EasyOfficeError, RichRun};

/// The complex fields of the body: how many are open, the open one that wraps a generated block with the depth it began at,
/// and how many index entry marks were kept (a file past [`MAX_INDEX_MARKS`] keeps the first ones, as bookmarks do).
#[derive(Default)]
pub(super) struct GeneratedFields {
    depth: usize,
    block: Option<(usize, RichTocSource)>,
    marks: usize,
}

impl DocxWalker {
    /// The state of a new paragraph: inside the field of a generated block it holds that block's source.
    pub(super) fn new_para_state(&self) -> ParaState {
        ParaState {
            toc_source: self
                .generated
                .block
                .as_ref()
                .map(|(_, source)| source.clone())
                .unwrap_or_default(),
            ..ParaState::default()
        }
    }

    /// A complex field begins.
    pub(super) fn generated_field_begins(&mut self) {
        self.generated.depth += 1;
    }

    /// The instruction of a field is complete (`w:fldChar` separate): one of a table of figures or an index starts a block,
    /// whose paragraphs (this one and the ones until it ends) are the block's.
    pub(super) fn generated_field_separates(&mut self, instruction: Option<&str>) {
        if self.generated.block.is_some() {
            return;
        }
        let Some(source) = instruction.and_then(parse_block_instruction) else {
            return;
        };
        if let Some(top) = self.paras.last_mut() {
            top.toc_source = source.clone();
        }
        self.generated.block = Some((self.generated.depth, source));
    }

    /// A complex field ends: the block it wrapped is over, and an index entry mark (`XE`, which shows nothing) becomes a run
    /// of no text that holds the instruction.
    pub(super) fn generated_field_ends(&mut self) -> Result<(), EasyOfficeError> {
        if self
            .generated
            .block
            .as_ref()
            .is_some_and(|(depth, _)| *depth == self.generated.depth)
        {
            self.generated.block = None;
        }
        self.generated.depth = self.generated.depth.saturating_sub(1);
        let code = self.field_code.take().or_else(|| {
            let instruction = self.field_instruction.as_deref()?;
            safe_field_code(instruction)
        });
        match code.filter(|c| field_code_verb(c) == "XE") {
            Some(code) => self.push_index_mark(code),
            None => Ok(()),
        }
    }

    fn push_index_mark(&mut self, code: String) -> Result<(), EasyOfficeError> {
        if self.generated.marks >= MAX_INDEX_MARKS {
            return Ok(());
        }
        self.generated.marks += 1;
        if let Some(top) = self.paras.last_mut() {
            self.text_budget.charge_run(code.len(), "DOCX 색인 항목")?;
            top.runs.push(RichRun {
                field_code: Some(code),
                ..RichRun::default()
            });
        }
        Ok(())
    }
}
