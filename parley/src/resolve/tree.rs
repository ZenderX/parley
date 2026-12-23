// Copyright 2021 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Hierarchical tree based style application.
use alloc::{string::String, vec::Vec};

use crate::style::{TextWrapMode, WhiteSpaceCollapse};

use super::{Brush, ResolvedProperty, ResolvedStyle, StyleRun};

#[derive(Debug, Clone)]
struct StyleTreeNode<B: Brush> {
    parent: Option<usize>,
    style: ResolvedStyle<B>,
    style_id: Option<u16>,
}

/// Builder for constructing a tree of styles
#[derive(Clone)]
pub(crate) struct TreeStyleBuilder<B: Brush> {
    tree: Vec<StyleTreeNode<B>>,
    style_table: Vec<ResolvedStyle<B>>,
    style_runs: Vec<StyleRun>,
    white_space_collapse: WhiteSpaceCollapse,
    text: String,
    uncommitted_text: String,
    current_span: usize,
    /// Whether the next collapsible space collapses away: at the start of the text, after a
    /// forced break and after another collapsible space, in whichever span that was.
    drop_space: bool,
    /// The style of a collapsible space held back until content follows it on its line.
    pending_space: Option<u16>,
    /// Span ends pushed while a space was held back.
    ends_before_space: Vec<usize>,
    /// Span ends whose held back space was committed, so that they follow it.
    ends_after_space: Vec<usize>,
}

impl<B: Brush> TreeStyleBuilder<B> {
    fn current_style(&self) -> ResolvedStyle<B> {
        self.tree[self.current_span].style.clone()
    }
}

impl<B: Brush> Default for TreeStyleBuilder<B> {
    fn default() -> Self {
        Self {
            tree: Vec::new(),
            style_table: Vec::new(),
            style_runs: Vec::new(),
            white_space_collapse: WhiteSpaceCollapse::Preserve,
            text: String::new(),
            uncommitted_text: String::new(),
            current_span: usize::MAX,
            drop_space: true,
            pending_space: None,
            ends_before_space: Vec::new(),
            ends_after_space: Vec::new(),
        }
    }
}

impl<B: Brush> TreeStyleBuilder<B> {
    /// Prepares the builder for accepting a tree of styles and text.
    ///
    /// The provided `root_style` is the default style applied to all text unless overridden.
    pub(crate) fn begin(&mut self, root_style: ResolvedStyle<B>) {
        self.tree.clear();
        self.style_table.clear();
        self.style_runs.clear();
        self.white_space_collapse = WhiteSpaceCollapse::Preserve;
        self.text.clear();
        self.uncommitted_text.clear();

        self.tree.push(StyleTreeNode {
            parent: None,
            style: root_style,
            style_id: None,
        });
        self.current_span = 0;
        self.drop_space = true;
        self.pending_space = None;
        self.ends_before_space.clear();
        self.ends_after_space.clear();
    }

    pub(crate) fn set_white_space_mode(&mut self, white_space_collapse: WhiteSpaceCollapse) {
        // Text pushed so far keeps the mode it was pushed in
        self.push_uncommitted_text();
        self.white_space_collapse = white_space_collapse;
    }

    /// Commits the text of the current span, collapsing white space as
    /// [CSS Text](https://www.w3.org/TR/css-text-3/#white-space-phase-1) does: across span
    /// edges, which by themselves collapse nothing.
    pub(crate) fn push_uncommitted_text(&mut self) {
        if self.uncommitted_text.is_empty() {
            return;
        }
        let mut text = core::mem::take(&mut self.uncommitted_text);
        match self.white_space_collapse {
            WhiteSpaceCollapse::Preserve => {
                // A collapsible space before a preserved segment break is removed
                if text.starts_with('\n') {
                    self.pending_space = None;
                    self.ends_before_space.clear();
                } else {
                    self.commit_pending_space();
                }
                let style_index = self.resolve_current_style_id();
                self.push_run(style_index, &text);
                self.drop_space = text.ends_with('\n');
            }
            WhiteSpaceCollapse::Collapse => {
                let style_index = self.resolve_current_style_id();
                let mut words = text.split(|c: char| c.is_ascii_whitespace());
                let mut separated = false;
                for word in &mut words {
                    if separated && !self.drop_space {
                        self.pending_space = Some(style_index);
                        self.drop_space = true;
                    }
                    separated = true;
                    if !word.is_empty() {
                        self.commit_pending_space();
                        self.push_run(style_index, word);
                        self.drop_space = false;
                    }
                }
            }
        }
        // Keep the buffer's allocation for the next span
        text.clear();
        self.uncommitted_text = text;
    }

    fn commit_pending_space(&mut self) {
        if let Some(style_index) = self.pending_space.take() {
            self.push_run(style_index, " ");
            self.ends_after_space.append(&mut self.ends_before_space);
        }
    }

    /// Commits the text before an in-flow inline box, which keeps the space before it.
    pub(crate) fn push_inline_box(&mut self) {
        self.push_uncommitted_text();
        self.commit_pending_space();
        self.drop_space = false;
    }

    /// Commits the text before a span's start edge. A space from before the span stays
    /// before the edge, and the edge itself collapses nothing.
    pub(crate) fn push_span_start(&mut self) {
        self.push_uncommitted_text();
        self.commit_pending_space();
    }

    /// Commits the text before a span's end edge, the box at `index`. A space still held
    /// back goes before the edge only if content follows it on the line.
    pub(crate) fn push_span_end(&mut self, index: usize) {
        self.push_uncommitted_text();
        if self.pending_space.is_some() {
            self.ends_before_space.push(index);
        }
    }

    /// The span ends which the text pushed since put a space before.
    pub(crate) fn ends_after_space(&self) -> &[usize] {
        &self.ends_after_space
    }

    fn push_run(&mut self, style_index: u16, text: &str) {
        let start = self.text.len();
        self.text.push_str(text);
        let end = self.text.len();
        match self.style_runs.last_mut() {
            Some(run) if run.style_index == style_index => run.range.end = end,
            _ => self.style_runs.push(StyleRun {
                style_index,
                range: start..end,
            }),
        }
    }

    fn resolve_current_style_id(&mut self) -> u16 {
        if let Some(style_id) = self.tree[self.current_span].style_id {
            return style_id;
        }
        let style_id = self.style_table.len() as u16;
        self.style_table.push(self.current_style());
        self.tree[self.current_span].style_id = Some(style_id);
        style_id
    }

    pub(crate) fn root_style(&self) -> &ResolvedStyle<B> {
        &self.tree[0].style
    }

    pub(crate) fn current_text_wrap_mode(&self) -> TextWrapMode {
        self.tree[self.current_span].style.text_wrap_mode
    }

    pub(crate) fn current_text_len(&self) -> usize {
        self.text.len()
    }

    pub(crate) fn push_style_span(&mut self, style: ResolvedStyle<B>) {
        self.push_uncommitted_text();

        self.tree.push(StyleTreeNode {
            parent: Some(self.current_span),
            style,
            style_id: None,
        });
        self.current_span = self.tree.len() - 1;
    }

    pub(crate) fn push_style_modification_span(
        &mut self,
        properties: impl Iterator<Item = ResolvedProperty<B>>,
    ) {
        let mut style = self.current_style();
        for prop in properties {
            style.apply(prop.clone());
        }
        self.push_style_span(style);
    }

    pub(crate) fn pop_style_span(&mut self) {
        self.push_uncommitted_text();

        self.current_span = self.tree[self.current_span]
            .parent
            .expect("Popped root style");
    }

    /// Pushes a property that covers the specified range of text.
    pub(crate) fn push_text(&mut self, text: &str) {
        if !text.is_empty() {
            self.uncommitted_text.push_str(text);
        }
    }

    /// Computes style table + style runs and returns the final text buffer.
    pub(crate) fn finish(
        &mut self,
        style_table: &mut Vec<ResolvedStyle<B>>,
        style_runs: &mut Vec<StyleRun>,
    ) -> String {
        while self.tree[self.current_span].parent.is_some() {
            self.pop_style_span();
        }

        // The space still pending ends the block, so it is dropped
        self.push_uncommitted_text();

        style_table.clear();
        style_runs.clear();
        style_table.extend_from_slice(&self.style_table);
        style_runs.extend_from_slice(&self.style_runs);

        core::mem::take(&mut self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use alloc::vec::Vec;
    use core::ops::Range;

    #[test]
    fn reuses_style_id_when_returning_to_parent_span() {
        let mut builder = TreeStyleBuilder::<u32>::default();
        builder.begin(ResolvedStyle::default());
        builder.push_text("A");
        builder.push_style_modification_span([ResolvedProperty::FontSize(20.)].into_iter());
        builder.push_text("B");
        builder.pop_style_span();
        builder.push_text("C");

        let mut style_table = Vec::new();
        let mut style_runs = Vec::new();
        let text = builder.finish(&mut style_table, &mut style_runs);

        assert_eq!(text, "ABC");
        assert_eq!(style_table.len(), 2);
        assert_eq!(style_runs.len(), 3);
        assert_eq!(style_runs[0].style_index, 0);
        assert_eq!(style_runs[1].style_index, 1);
        assert_eq!(style_runs[2].style_index, 0);
        assert_eq!(style_runs[0].range, Range { start: 0, end: 1 });
        assert_eq!(style_runs[1].range, Range { start: 1, end: 2 });
        assert_eq!(style_runs[2].range, Range { start: 2, end: 3 });
    }

    #[test]
    fn reuses_root_style_id_across_multiple_pop_return_cycles() {
        let mut builder = TreeStyleBuilder::<u32>::default();
        builder.begin(ResolvedStyle::default());
        builder.push_text("A");
        builder.push_style_modification_span([ResolvedProperty::FontSize(20.)].into_iter());
        builder.push_text("B");
        builder.pop_style_span();
        builder.push_text("C");
        builder.push_style_modification_span([ResolvedProperty::LetterSpacing(1.)].into_iter());
        builder.push_text("D");
        builder.pop_style_span();
        builder.push_text("E");

        let mut style_table = Vec::new();
        let mut style_runs = Vec::new();
        let text = builder.finish(&mut style_table, &mut style_runs);

        assert_eq!(text, "ABCDE");
        assert_eq!(style_table.len(), 3);
        assert_eq!(style_runs.len(), 5);
        assert_eq!(style_runs[0].style_index, 0);
        assert_eq!(style_runs[1].style_index, 1);
        assert_eq!(style_runs[2].style_index, 0);
        assert_eq!(style_runs[3].style_index, 2);
        assert_eq!(style_runs[4].style_index, 0);
    }

    #[test]
    fn reuses_parent_and_root_style_ids_after_nested_pop() {
        let mut builder = TreeStyleBuilder::<u32>::default();
        builder.begin(ResolvedStyle::default());
        builder.push_text("R");
        builder.push_style_modification_span([ResolvedProperty::FontSize(20.)].into_iter());
        builder.push_text("A");
        builder.push_style_modification_span([ResolvedProperty::LetterSpacing(1.)].into_iter());
        builder.push_text("B");
        builder.pop_style_span();
        builder.push_text("C");
        builder.pop_style_span();
        builder.push_text("D");

        let mut style_table = Vec::new();
        let mut style_runs = Vec::new();
        let text = builder.finish(&mut style_table, &mut style_runs);

        assert_eq!(text, "RABCD");
        assert_eq!(style_table.len(), 3);
        assert_eq!(style_runs.len(), 5);
        assert_eq!(style_runs[0].style_index, 0);
        assert_eq!(style_runs[1].style_index, 1);
        assert_eq!(style_runs[2].style_index, 2);
        assert_eq!(style_runs[3].style_index, 1);
        assert_eq!(style_runs[4].style_index, 0);
    }

    fn collapsed(build: impl FnOnce(&mut TreeStyleBuilder<u32>)) -> String {
        let mut builder = TreeStyleBuilder::<u32>::default();
        builder.begin(ResolvedStyle::default());
        builder.set_white_space_mode(WhiteSpaceCollapse::Collapse);
        build(&mut builder);
        builder.finish(&mut Vec::new(), &mut Vec::new())
    }

    fn span(builder: &mut TreeStyleBuilder<u32>, text: &str) {
        builder.push_style_span(ResolvedStyle::default());
        builder.push_text(text);
        builder.pop_style_span();
    }

    #[test]
    fn span_edges_collapse_nothing_by_themselves() {
        let text = collapsed(|b| {
            b.push_text("  ");
            span(b, " The quick ");
            span(b, "");
            span(b, " brown ");
            b.push_text("fox");
            span(b, " jumps  ");
        });
        assert_eq!(text, "The quick brown fox jumps");
    }

    #[test]
    fn forced_breaks_and_boxes_bound_the_collapsing() {
        let text = collapsed(|b| {
            b.push_text("a ");
            b.set_white_space_mode(WhiteSpaceCollapse::Preserve);
            span(b, "\n");
            b.set_white_space_mode(WhiteSpaceCollapse::Collapse);
            b.push_text(" b ");
            b.push_inline_box();
            b.push_text(" c ");
            b.set_white_space_mode(WhiteSpaceCollapse::Preserve);
            span(b, "  d ");
            b.set_white_space_mode(WhiteSpaceCollapse::Collapse);
            b.push_text(" e ");
        });
        assert_eq!(text, "a\nb  c   d  e");
    }
}
