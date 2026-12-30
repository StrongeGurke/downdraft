//! Bookkeeping for dynamic segmentation.
//!
//! A download starts as one segment. Whenever a connection has nothing to do
//! it adopts an abandoned segment or takes over the second half of the largest
//! remaining one, so all connections stay busy until the very end.

use crate::model::Segment;

/// Segments are only split when both halves keep at least this many bytes.
pub const MIN_SPLIT: u64 = 512 * 1024;

#[derive(Debug, Clone, Copy)]
struct Slot {
    seg: Segment,
    owned: bool,
}

#[derive(Debug, Default)]
pub struct SegmentTable {
    slots: Vec<Slot>,
    splittable: bool,
}

impl SegmentTable {
    pub fn new(total: u64, splittable: bool) -> Self {
        Self::restore(&[Segment { start: 0, pos: 0, end: total }], splittable)
    }

    pub fn restore(segments: &[Segment], splittable: bool) -> Self {
        let slots = segments.iter().map(|&seg| Slot { seg, owned: false }).collect();
        Self { slots, splittable }
    }

    /// Hands out work, or `None` when nothing is left that is worth sharing.
    pub fn claim(&mut self) -> Option<usize> {
        if let Some(i) = self.slots.iter().position(|s| !s.owned && s.seg.remaining() > 0) {
            self.slots[i].owned = true;
            return Some(i);
        }
        if !self.splittable {
            return None;
        }
        let victim = self.slots.iter_mut().max_by_key(|s| s.seg.remaining())?;
        if victim.seg.remaining() < 2 * MIN_SPLIT {
            return None;
        }
        let end = victim.seg.end;
        let mid = victim.seg.pos + victim.seg.remaining() / 2;
        victim.seg.end = mid;
        self.slots.push(Slot { seg: Segment { start: mid, pos: mid, end }, owned: true });
        Some(self.slots.len() - 1)
    }

    /// Whether another connection would find something to do.
    pub fn has_work(&self) -> bool {
        self.slots.iter().any(|s| {
            let left = s.seg.remaining();
            !s.owned && left > 0 || self.splittable && left >= 2 * MIN_SPLIT
        })
    }

    pub fn release(&mut self, i: usize) {
        self.slots[i].owned = false;
    }

    pub fn get(&self, i: usize) -> Segment {
        self.slots[i].seg
    }

    /// Records `n` written bytes. The end may have moved closer since the data
    /// was requested, so the position never passes it.
    pub fn advance(&mut self, i: usize, n: u64) {
        let seg = &mut self.slots[i].seg;
        seg.pos = (seg.pos + n).min(seg.end);
    }

    /// Ends a segment of unknown length at its current position.
    pub fn close(&mut self, i: usize) {
        self.slots[i].seg.end = self.slots[i].seg.pos;
    }

    pub fn is_done(&self) -> bool {
        self.slots.iter().all(|s| s.seg.remaining() == 0)
    }

    pub fn downloaded(&self) -> u64 {
        self.slots.iter().map(|s| s.seg.pos - s.seg.start).sum()
    }

    /// Segments ordered by offset, with finished neighbours merged so the list
    /// does not grow without bound.
    pub fn snapshot(&self) -> Vec<Segment> {
        let mut all: Vec<Segment> = self.slots.iter().map(|s| s.seg).collect();
        all.sort_unstable_by_key(|s| s.start);
        let mut out: Vec<Segment> = Vec::with_capacity(all.len());
        for seg in all {
            match out.last_mut() {
                Some(prev) if prev.remaining() == 0 && prev.end == seg.start => {
                    prev.pos = seg.pos;
                    prev.end = seg.end;
                }
                _ => out.push(seg),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MB: u64 = 1024 * 1024;

    fn assert_covers(t: &SegmentTable, total: u64) {
        let mut at = 0;
        for s in t.snapshot() {
            assert_eq!(s.start, at, "gap or overlap");
            at = s.end;
        }
        assert_eq!(at, total);
    }

    #[test]
    fn splits_largest_remaining_segment() {
        let mut t = SegmentTable::new(64 * MB, true);
        let a = t.claim().unwrap();
        t.advance(a, 32 * MB);
        let b = t.claim().unwrap();
        assert_eq!(t.get(b), Segment { start: 48 * MB, pos: 48 * MB, end: 64 * MB });
        assert_eq!(t.get(a).end, 48 * MB);
        assert_covers(&t, 64 * MB);
    }

    #[test]
    fn prefers_abandoned_segments() {
        let mut t = SegmentTable::new(64 * MB, true);
        let a = t.claim().unwrap();
        let _b = t.claim().unwrap();
        t.advance(a, MB);
        t.release(a);
        assert_eq!(t.claim(), Some(a));
        assert_eq!(t.get(a).pos, MB);
    }

    #[test]
    fn refuses_tiny_or_unsplittable_work() {
        let mut t = SegmentTable::new(2 * MIN_SPLIT - 1, true);
        assert!(t.claim().is_some());
        assert!(t.claim().is_none());
        let mut t = SegmentTable::new(64 * MB, false);
        assert!(t.claim().is_some());
        assert!(t.claim().is_none());
    }

    #[test]
    fn progress_never_passes_a_moved_end() {
        let mut t = SegmentTable::new(2 * MIN_SPLIT, true);
        let a = t.claim().unwrap();
        let _b = t.claim().unwrap();
        t.advance(a, 2 * MIN_SPLIT);
        assert_eq!(t.get(a).remaining(), 0);
        assert_eq!(t.downloaded(), MIN_SPLIT);
        assert!(!t.is_done());
    }

    #[test]
    fn many_workers_always_cover_the_file() {
        let total = 100 * MB + 7;
        let mut t = SegmentTable::new(total, true);
        let mut work: Vec<usize> = (0..32).filter_map(|_| t.claim()).collect();
        let mut step = 1u64;
        while let Some(i) = work.pop() {
            step = step * 7 % 3_000_017;
            t.advance(i, step + 1);
            assert_covers(&t, total);
            if t.get(i).remaining() > 0 {
                work.insert(0, i);
            } else if let Some(n) = t.claim() {
                work.insert(0, n);
            }
        }
        assert!(t.is_done());
        assert_eq!(t.downloaded(), total);
        assert_eq!(t.snapshot().len(), 1);
    }
}
