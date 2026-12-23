// Copyright 2024 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

/// A box to be laid out inline with text
#[derive(PartialEq, Debug, Clone)]
pub struct InlineBox {
    /// User-specified identifier for the box, which can be used by the user to determine which box in
    /// parley's output corresponds to which box in its input.
    pub id: u64,
    /// Whether the box is in-flow (takes up space in the layout) or out-of-flow (e.g. absolutely positioned or floated)
    pub kind: InlineBoxKind,
    /// The byte offset into the underlying text string at which the box should be placed.
    /// This must not be within a Unicode code point.
    pub index: usize,
    /// The width of the box in pixels
    pub width: f32,
    /// The height of the box in pixels
    pub height: f32,
}

/// The root style's metrics, in layout units, that every line with content holds.
///
/// With a strut set, lines are sized as CSS sizes them: each run and box reaches its own
/// distance above and below the baseline, and the line holds the furthest of each.
#[derive(PartialEq, Debug, Clone, Copy)]
pub struct Strut {
    /// Typographic ascent of the root font.
    pub ascent: f32,
    /// Typographic descent of the root font.
    pub descent: f32,
    /// Line height of the root style.
    pub line_height: f32,
}

/// Where an in-flow box sits in its line. A box without one has its bottom on the baseline.
#[derive(PartialEq, Debug, Clone, Copy)]
pub enum BoxAlign {
    /// The box's top is this far above the line's baseline.
    Baseline(f32),
    /// The box's top is the line's top.
    Top,
    /// The box's bottom is the line's bottom.
    Bottom,
}

/// Whether a box is in-flow (takes up space in the layout) or out-of-flow (e.g. absolutely positioned)
/// or custom-out-of-flow (line-breaking should yield control flow)
#[derive(PartialEq, Debug, Clone, Copy)]
pub enum InlineBoxKind {
    /// `InFlow` boxes take up space in the layout and flow in line with text
    ///
    /// They correspond to `display: inline-block` boxes in CSS.
    InFlow,
    /// `OutOfFlow` boxes are assigned a position as if they were a zero-sized inline box, but
    /// do not take up space in the layout.
    ///
    /// They correspond to `position: absolute` boxes in CSS.
    OutOfFlow,
    /// `CustomOutOfFlow` boxes also do not take up space in the layout, but they are not assigned a position
    /// by Parley. When they are encountered, control flow is yielded back to the caller who is then responsible
    /// for laying out the box.
    ///
    /// They can be used to implement advanced layout modes such as CSS's `float`
    CustomOutOfFlow,
    /// The start margin, border and padding of a non-atomic inline box, `width` wide.
    ///
    /// It takes that room on the line without collapsing white space, and lines never
    /// break between it and the content after it.
    SpanStart,
    /// The end margin, border and padding of a non-atomic inline box, `width` wide.
    ///
    /// Lines never break between it and the content before it.
    SpanEnd,
}

impl InlineBoxKind {
    /// Whether the box is an edge of a non-atomic inline box.
    pub fn is_span_edge(self) -> bool {
        matches!(self, Self::SpanStart | Self::SpanEnd)
    }

    /// Whether the box moves what follows it along the line.
    pub fn takes_space(self) -> bool {
        matches!(self, Self::InFlow | Self::SpanStart | Self::SpanEnd)
    }
}
