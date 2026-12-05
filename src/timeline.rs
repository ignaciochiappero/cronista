//! The editor's timeline: the media split into sections, each one kept (transcribed) or
//! skipped. Editing never touches the media file; it only decides which time ranges get
//! transcribed, so transcript times always match the original.

/// Cuts closer than this to an existing cut (or to the edges) are ignored.
pub const MIN_SECTION: f64 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Section {
    pub start: f64,
    pub end: f64,
    pub keep: bool,
}

#[derive(Debug, Clone)]
pub struct Timeline {
    duration: f64,
    sections: Vec<Section>,
    undo: Vec<Vec<Section>>,
    redo: Vec<Vec<Section>>,
}

impl Timeline {
    pub fn new(duration: f64) -> Self {
        let duration = duration.max(0.0);
        Self {
            duration,
            sections: vec![Section {
                start: 0.0,
                end: duration,
                keep: true,
            }],
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// Index of the section under `t`, clamped to the first and last section.
    pub fn section_at(&self, t: f64) -> usize {
        self.sections
            .iter()
            .position(|s| t < s.end)
            .unwrap_or(self.sections.len() - 1)
    }

    /// Cuts the section under `t` in two. Returns false when `t` is too close to a cut.
    pub fn split_at(&mut self, t: f64) -> bool {
        let i = self.section_at(t);
        let s = self.sections[i];
        if t - s.start < MIN_SECTION || s.end - t < MIN_SECTION {
            return false;
        }
        self.checkpoint();
        self.sections[i].end = t;
        self.sections.insert(i + 1, Section { start: t, ..s });
        true
    }

    /// Marks a section as kept or skipped. Returns false when nothing changed.
    pub fn set_keep(&mut self, index: usize, keep: bool) -> bool {
        match self.sections.get(index) {
            Some(s) if s.keep != keep => {
                self.checkpoint();
                self.sections[index].keep = keep;
                true
            }
            _ => false,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(prev) => {
                self.redo.push(std::mem::replace(&mut self.sections, prev));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push(std::mem::replace(&mut self.sections, next));
                true
            }
            None => false,
        }
    }

    /// Time ranges to transcribe, with touching kept sections merged.
    pub fn kept_ranges(&self) -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = Vec::new();
        for s in self.sections.iter().filter(|s| s.keep) {
            match out.last_mut() {
                Some(last) if (last.1 - s.start).abs() < 1e-9 => last.1 = s.end,
                _ => out.push((s.start, s.end)),
            }
        }
        out
    }

    pub fn kept_seconds(&self) -> f64 {
        self.kept_ranges().iter().map(|(a, b)| b - a).sum()
    }

    pub fn keeps_everything(&self) -> bool {
        self.sections.iter().all(|s| s.keep)
    }

    fn checkpoint(&mut self) {
        self.undo.push(self.sections.clone());
        self.redo.clear();
    }
}
