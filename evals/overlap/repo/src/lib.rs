/// From `start` up to but not including `end`. Empty if `end` is not after `start`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval {
    pub start: i64,
    pub end: i64,
}

impl Interval {
    pub fn is_empty(self) -> bool {
        self.end <= self.start
    }

    /// An empty interval overlaps nothing.
    pub fn overlaps(self, other: Self) -> bool {
        !self.is_empty() && !other.is_empty() && self.start < other.end && other.start < self.end
    }
}

/// How many pairs of intervals overlap.
pub fn count_overlaps(intervals: &[Interval]) -> u64 {
    let mut count = 0;
    for (i, a) in intervals.iter().enumerate() {
        for b in &intervals[i + 1..] {
            if a.overlaps(*b) {
                count += 1;
            }
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touching_is_not_overlapping() {
        let at = |start, end| Interval { start, end };
        assert_eq!(count_overlaps(&[at(0, 5), at(5, 9), at(4, 6)]), 2);
    }
}
