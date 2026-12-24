// Copyright 2026 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Line breaking over random items: it ends, and places every item once and in order.

use alloc::vec::Vec;

use super::test_builders::create_font_context;
use super::utils::ColorBrush;
use crate::data::{LayoutItem, LayoutItemKind};
use crate::{
    InlineBox, InlineBoxKind, Layout, LayoutContext, OverflowWrap, StyleProperty, TextStyle,
    TextWrapMode, TreeBuilder, WhiteSpaceCollapse, YieldData,
};

struct Random(u64);

impl Random {
    fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % count as u64) as usize
    }

    fn one_of<T: Copy>(&mut self, values: &[T]) -> T {
        values[self.below(values.len())]
    }
}

const TEXT: &[&str] = &[
    "a",
    "a",
    "aaaaaaaaaaaa",
    " ",
    " ",
    "  ",
    "b-c",
    "fi",
    "\n",
    "\u{ad}",
    "\u{a0}",
    "أب",
    "",
];
const WIDTHS: &[f32] = &[-20.0, 0.0, 3.0, 12.0, 40.0, 400.0];
const ADVANCES: &[f32] = &[-5.0, 0.0, 1.0, 17.0, 45.0, 90.0, 300.0, f32::INFINITY];

fn push_items(builder: &mut TreeBuilder<'_, ColorBrush>, random: &mut Random) {
    let mut open = 0;
    let mut id = 0;
    let push_box = |builder: &mut TreeBuilder<'_, ColorBrush>, kind, width: f32, id: &mut u64| {
        *id += 1;
        builder.push_inline_box(InlineBox {
            id: *id,
            kind,
            index: 0,
            width,
            height: 10.0,
        });
    };
    for _ in 0..random.below(12) {
        match random.below(8) {
            0 => {
                let properties = [
                    StyleProperty::TextWrapMode(
                        random.one_of(&[TextWrapMode::Wrap, TextWrapMode::NoWrap]),
                    ),
                    StyleProperty::OverflowWrap(
                        random.one_of(&[OverflowWrap::Normal, OverflowWrap::Anywhere]),
                    ),
                    StyleProperty::FontSize(random.one_of(&[10.0, 16.0, 30.0])),
                ];
                builder.push_style_modification_span(&properties);
                builder.set_white_space_mode(
                    random.one_of(&[WhiteSpaceCollapse::Collapse, WhiteSpaceCollapse::Preserve]),
                );
                push_box(
                    builder,
                    InlineBoxKind::SpanStart,
                    random.one_of(WIDTHS),
                    &mut id,
                );
                open += 1;
            }
            1 if open > 0 => {
                push_box(
                    builder,
                    InlineBoxKind::SpanEnd,
                    random.one_of(WIDTHS),
                    &mut id,
                );
                builder.pop_style_span();
                open -= 1;
            }
            2 => {
                let kind = random.one_of(&[
                    InlineBoxKind::InFlow,
                    InlineBoxKind::OutOfFlow,
                    InlineBoxKind::CustomOutOfFlow,
                ]);
                push_box(builder, kind, random.one_of(WIDTHS), &mut id);
            }
            _ => builder.push_text(random.one_of(TEXT)),
        }
    }
    for _ in 0..open {
        push_box(
            builder,
            InlineBoxKind::SpanEnd,
            random.one_of(WIDTHS),
            &mut id,
        );
        builder.pop_style_span();
    }
}

/// Puts runs without a cluster between the items. Shaping drops such a run, and line
/// breaking must not count on it: breaking steps over one as over any run.
fn push_empty_runs(layout: &mut Layout<ColorBrush>, random: &mut Random) {
    let data = &mut layout.data;
    let Some(template) = data.runs.first().cloned() else {
        return;
    };
    let mut next_cluster = 0;
    let mut index = 0;
    while index <= data.items.len() {
        if random.below(3) == 0 {
            let mut run = template.clone();
            run.cluster_range = next_cluster..next_cluster;
            run.advance = 0.0;
            data.runs.push(run);
            data.items.insert(
                index,
                LayoutItem {
                    kind: LayoutItemKind::TextRun,
                    index: data.runs.len() - 1,
                    bidi_level: 0,
                },
            );
            index += 1;
        }
        match data.items.get(index) {
            Some(item) if item.kind == LayoutItemKind::TextRun => {
                next_cluster = data.runs[item.index].cluster_range.end;
            }
            _ => {}
        }
        index += 1;
    }
}

/// Breaks as a caller placing floats does, narrowing lines and breaking some again.
fn break_and_check(layout: &mut Layout<ColorBrush>, random: &mut Random) {
    let advance = random.one_of(ADVANCES);
    // Three calls a line: a line is broken again at most twice
    let call_bound = 3 * (layout.data.clusters.len() + layout.data.inline_boxes.len() + 1);
    let mut yielded = Vec::new();
    let mut breaker = layout.break_lines();
    breaker.state_mut().set_layout_max_advance(advance);
    breaker.state_mut().set_line_max_advance(advance);
    let mut calls = 0;
    let mut reverts = 0;
    while let Some(yield_data) = breaker.break_next() {
        calls += 1;
        assert!(
            calls <= call_bound,
            "more than {call_bound} calls at {advance}"
        );
        match yield_data {
            YieldData::LineBreak(_) => {
                if reverts < 2 && random.below(8) == 0 && breaker.revert() {
                    reverts += 1;
                    let narrower = advance - random.one_of(&[0.0, 5.0, 40.0]);
                    breaker.state_mut().set_line_max_advance(narrower);
                } else {
                    reverts = 0;
                    breaker.state_mut().set_line_max_advance(advance);
                }
            }
            YieldData::InlineBoxBreak(data) => {
                yielded.push(data.inline_box_index);
                breaker
                    .state_mut()
                    .append_inline_box_to_line(data.advance, 0.0);
            }
            YieldData::MaxHeightExceeded(_) => unreachable!("no height limit is set"),
        }
    }
    breaker.finish();
    // A reverted line hands its boxes out again
    yielded.dedup();
    assert!(
        yielded.windows(2).all(|pair| pair[0] < pair[1]),
        "a box was handed out twice: {yielded:?}"
    );

    let data = &layout.data;
    let mut boxes = Vec::new();
    let mut next_cluster = 0;
    for (number, line) in data.lines.iter().enumerate() {
        let items = &data.line_items[line.item_range.clone()];
        let mut of_line: Vec<usize> = items
            .iter()
            .filter(|item| item.kind == LayoutItemKind::InlineBox)
            .map(|item| item.index)
            .collect();
        let mut ranges: Vec<_> = items
            .iter()
            .filter(|item| item.kind == LayoutItemKind::TextRun && !item.cluster_range.is_empty())
            .map(|item| item.cluster_range.clone())
            .collect();
        assert!(
            number + 1 == data.lines.len() || !of_line.is_empty() || !ranges.is_empty(),
            "line {number} holds nothing at {advance}"
        );
        // Bidi reorders the items within a line
        of_line.sort_unstable();
        boxes.extend(of_line);
        ranges.sort_unstable_by_key(|range| range.start);
        for range in ranges {
            assert_eq!(range.start, next_cluster, "clusters at {advance}");
            next_cluster = range.end;
        }
    }
    let expected: Vec<usize> = data
        .items
        .iter()
        .filter(|item| item.kind == LayoutItemKind::InlineBox)
        .map(|item| item.index)
        .collect();
    assert_eq!(boxes, expected, "boxes at {advance}");
    assert_eq!(next_cluster, data.clusters.len(), "clusters at {advance}");
}

/// A line that consumes nothing repeats forever and allocates without end, so any mix of
/// span edges, boxes and text at any width must finish within a call per item.
#[test]
fn random_items_break_into_a_bounded_number_of_lines() {
    let mut font_context = create_font_context();
    let mut layout_context: LayoutContext<ColorBrush> = LayoutContext::new();
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let mut layout = Layout::default();
    let root = TextStyle {
        font_family: "Roboto".into(),
        ..Default::default()
    };
    for sequence in 0..200_000 {
        let seed = random.0;
        let mut builder = layout_context.tree_builder(&mut font_context, 1.0, true, &root);
        push_items(&mut builder, &mut random);
        builder.build_into(&mut layout);
        if sequence % 2 == 1 {
            push_empty_runs(&mut layout, &mut random);
        }
        for _ in 0..4 {
            let result = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
                break_and_check(&mut layout, &mut random);
            }));
            assert!(result.is_ok(), "sequence {sequence}, seed {seed:#x}");
        }
    }
}
