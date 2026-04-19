use oxc_span::Span;

use crate::report::{LineCol, Location};

/// Line-and-column index mapper for UTF-8 source text.
pub struct LineIndex {
    line_starts: Vec<u32>,
}

impl LineIndex {
    pub fn new(source: &str) -> Self {
        let mut starts = vec![0u32];
        for (i, b) in source.bytes().enumerate() {
            if b == b'\n' {
                starts.push((i + 1) as u32);
            }
        }
        Self {
            line_starts: starts,
        }
    }

    pub fn offset_to_line_col(&self, offset: u32) -> (u32, u32) {
        let idx = match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let line = (idx + 1) as u32;
        let col = offset - self.line_starts[idx] + 1;
        (line, col)
    }
}

pub fn span_to_location(span: Span, line_index: &LineIndex) -> Location {
    let (start_line, start_col) = line_index.offset_to_line_col(span.start);
    let (end_line, end_col) = line_index.offset_to_line_col(span.end);
    Location {
        start: LineCol {
            line: start_line,
            col: start_col,
        },
        end: LineCol {
            line: end_line,
            col: end_col,
        },
    }
}
