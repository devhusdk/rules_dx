use core::ops::Range;

#[derive(Debug, Default)]
pub(crate) struct Layout {
    pub(crate) comments: Vec<Range<usize>>,
    pub(crate) line_starts: Vec<usize>,
    pub(crate) open_ends: Vec<Range<usize>>,
}

impl Layout {
    pub(crate) fn join(&mut self, text: &str, from: usize, to: usize) -> Option<usize> {
        let ends = text.get(from..to)?.match_indices('\n');
        let starts = ends.map(|(end, _)| from.saturating_add(end).saturating_add(1));
        self.line_starts.extend(starts);
        Some(to)
    }

    pub(crate) fn line_of(&self, offset: usize) -> Option<usize> {
        self.line_starts
            .partition_point(|&start| start <= offset)
            .checked_sub(1)
    }

    pub(crate) fn starts_open(&self, start: usize) -> bool {
        start == 0 || {
            let ends = &self.open_ends;
            let next = ends.partition_point(|end| end.end < start);
            ends.get(next).is_some_and(|end| end.end == start)
        }
    }
}
