//! A text input's text as GPUI shapes it: one `WrappedLine` per paragraph (GPUI splits on `\n`),
//! each wrapped at the input's width, and the map between byte offsets and positions in it.

use gpui::{
    App, Bounds, Pixels, Point, SharedString, TextAlign, TextRun, Window, WrappedLine, point, px,
};

#[derive(Debug)]
pub struct InputLayout {
    text: SharedString,
    paragraphs: Vec<WrappedLine>,
    /// Each paragraph's first byte in `text`.
    starts: Vec<usize>,
    line_height: Pixels,
}

impl InputLayout {
    /// `text` shaped with `runs`, wrapped at `wrap_width` when there is one; `None` when the
    /// text system fails.
    pub fn shape(
        text: &SharedString,
        runs: &[TextRun],
        font_size: Pixels,
        line_height: Pixels,
        wrap_width: Option<Pixels>,
        window: &Window,
    ) -> Option<Self> {
        let paragraphs: Vec<WrappedLine> = window
            .text_system()
            .shape_text(text.clone(), font_size, runs, wrap_width, None)
            .ok()?
            .into_iter()
            .collect();
        let mut starts = Vec::with_capacity(paragraphs.len());
        let mut start = 0;
        for paragraph in &paragraphs {
            starts.push(start);
            // The `\n` after it.
            start += paragraph.len() + 1;
        }
        Some(Self {
            text: text.clone(),
            paragraphs,
            starts,
            line_height,
        })
    }

    pub fn empty(line_height: Pixels) -> Self {
        Self {
            text: SharedString::default(),
            paragraphs: Vec::new(),
            starts: Vec::new(),
            line_height,
        }
    }

    /// What was shaped: the input's text, or its placeholder.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn line_height(&self) -> Pixels {
        self.line_height
    }

    /// How many lines it takes once wrapped; an empty text takes one.
    pub fn visual_lines(&self) -> usize {
        self.paragraphs
            .iter()
            .map(|paragraph| paragraph.wrap_boundaries().len() + 1)
            .sum::<usize>()
            .max(1)
    }

    /// The widest line.
    pub fn width(&self) -> Pixels {
        self.paragraphs
            .iter()
            .map(|paragraph| paragraph.width())
            .fold(Pixels::ZERO, Pixels::max)
    }

    fn rows(paragraph: &WrappedLine) -> usize {
        paragraph.wrap_boundaries().len() + 1
    }

    #[expect(clippy::cast_precision_loss, reason = "a text input's lines")]
    fn height_of(&self, rows: usize) -> Pixels {
        self.line_height * rows as f32
    }

    /// The top-left of the caret at `offset`, from the text's origin.
    pub fn position_for(&self, offset: usize) -> Point<Pixels> {
        let mut top = Pixels::ZERO;
        let last = self.paragraphs.len().saturating_sub(1);
        for (index, paragraph) in self.paragraphs.iter().enumerate() {
            let start = self.starts[index];
            if offset <= start + paragraph.len() || index == last {
                let local = offset.saturating_sub(start).min(paragraph.len());
                let at = paragraph
                    .position_for_index(local, self.line_height)
                    .unwrap_or_default();
                return point(at.x, top + at.y);
            }
            top += self.height_of(Self::rows(paragraph));
        }
        Point::default()
    }

    /// The offset nearest to `position`, from the text's origin.
    pub fn offset_for(&self, position: Point<Pixels>) -> usize {
        if position.y < Pixels::ZERO {
            return 0;
        }
        let mut top = Pixels::ZERO;
        for (index, paragraph) in self.paragraphs.iter().enumerate() {
            let height = self.height_of(Self::rows(paragraph));
            if position.y < top + height {
                let local = point(position.x.max(Pixels::ZERO), position.y - top);
                let found = paragraph
                    .closest_index_for_position(local, self.line_height)
                    .unwrap_or_else(|index| index);
                return self.starts[index] + found.min(paragraph.len());
            }
            top += height;
        }
        self.text.len()
    }

    /// The offset a line above (`-1`) or below (`1`) `offset`, at the same x; `None` past the
    /// first or last line.
    pub fn vertical_neighbour(&self, offset: usize, direction: i8) -> Option<usize> {
        let at = self.position_for(offset);
        let y = if direction < 0 {
            at.y - self.line_height
        } else {
            at.y + self.line_height
        };
        if y < Pixels::ZERO || y >= self.height_of(self.visual_lines()) {
            return None;
        }
        // The middle of the line, so rounding can't land on its neighbour.
        Some(self.offset_for(point(at.x, y + self.line_height / 2.)))
    }

    /// The rectangles that highlight `range`, one a line, `full_width` wide where a line is
    /// selected to its end; from the text's origin, moved by `origin`.
    pub fn selection_rects(
        &self,
        range: std::ops::Range<usize>,
        full_width: Pixels,
        origin: Point<Pixels>,
    ) -> Vec<Bounds<Pixels>> {
        let start = self.position_for(range.start);
        let end = self.position_for(range.end);
        let line = self.line_height;
        let rect = |left: Pixels, top: Pixels, right: Pixels| {
            Bounds::from_corners(
                origin + point(left, top),
                origin + point(right.max(left + px(1.)), top + line),
            )
        };
        if start.y == end.y {
            return vec![rect(start.x, start.y, end.x)];
        }
        let mut rects = vec![rect(start.x, start.y, full_width)];
        let mut top = start.y + line;
        while top < end.y {
            rects.push(rect(Pixels::ZERO, top, full_width));
            top += line;
        }
        rects.push(rect(Pixels::ZERO, end.y, end.x));
        rects
    }

    pub fn paint(
        &self,
        origin: Point<Pixels>,
        line_height: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut top = Pixels::ZERO;
        for paragraph in &self.paragraphs {
            // A failed paint leaves a paragraph blank rather than the frame.
            let _ = paragraph.paint(
                origin + point(Pixels::ZERO, top),
                line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
            top += self.height_of(Self::rows(paragraph));
        }
    }
}
