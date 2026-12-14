// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 TPT Solutions

//! Pure sub-allocation logic, with no GPU calls.
//!
//! [`RegionAllocator`] hands out aligned ranges from one fixed-size region. The
//! Vulkan layer keeps one region per `VkDeviceMemory` block, so this logic is
//! tested exhaustively without a driver.

use std::collections::BTreeMap;

/// Best-fit sub-allocator over a single region of `capacity` bytes.
///
/// Free space is kept as non-overlapping, non-adjacent ranges. Frees coalesce
/// with neighbours. Every free must match a prior allocation exactly, so
/// double frees and foreign frees are rejected.
#[derive(Debug, Clone)]
pub(crate) struct RegionAllocator {
    capacity: u64,
    /// Free ranges: start -> length.
    free: BTreeMap<u64, u64>,
    /// Live allocations: start -> length.
    allocated: BTreeMap<u64, u64>,
    used: u64,
}

fn align_up(value: u64, align: u64) -> Option<u64> {
    let mask = align - 1;
    value.checked_add(mask).map(|v| v & !mask)
}

/// Statistics accessors are used by tests and diagnostics.
#[allow(dead_code)]
impl RegionAllocator {
    /// Creates an allocator for a region of `capacity` bytes, all free.
    pub(crate) fn new(capacity: u64) -> Self {
        let mut free = BTreeMap::new();
        if capacity > 0 {
            free.insert(0, capacity);
        }
        Self {
            capacity,
            free,
            allocated: BTreeMap::new(),
            used: 0,
        }
    }

    /// Total size of the region.
    pub(crate) fn capacity(&self) -> u64 {
        self.capacity
    }

    /// Bytes currently allocated.
    pub(crate) fn used(&self) -> u64 {
        self.used
    }

    /// True when nothing is allocated, so the whole region could be released.
    pub(crate) fn is_empty(&self) -> bool {
        self.allocated.is_empty()
    }

    /// Size of the largest contiguous free range.
    pub(crate) fn largest_free(&self) -> u64 {
        self.free.values().copied().max().unwrap_or(0)
    }

    /// Allocates `size` bytes aligned to `align` (a power of two; 0 means 1).
    ///
    /// Picks the smallest free range that fits, which limits fragmentation.
    /// Returns the start offset, or `None` if no range fits.
    pub(crate) fn alloc(&mut self, size: u64, align: u64) -> Option<u64> {
        let align = align.max(1);
        if size == 0 || !align.is_power_of_two() {
            return None;
        }
        let mut best: Option<(u64, u64, u64)> = None; // (range length, range start, aligned start)
        for (&start, &len) in &self.free {
            let Some(aligned) = align_up(start, align) else {
                continue;
            };
            let pad = aligned - start;
            if pad.checked_add(size).is_some_and(|need| need <= len)
                && best.map_or(true, |(best_len, _, _)| len < best_len)
            {
                best = Some((len, start, aligned));
            }
        }
        let (len, start, aligned) = best?;
        self.free.remove(&start);
        if aligned > start {
            self.free.insert(start, aligned - start);
        }
        let end = start + len;
        let alloc_end = aligned + size;
        if alloc_end < end {
            self.free.insert(alloc_end, end - alloc_end);
        }
        self.allocated.insert(aligned, size);
        self.used += size;
        Some(aligned)
    }

    /// Returns an allocation to the region. Returns `false` if `(offset, size)` is not a live allocation.
    pub(crate) fn free(&mut self, offset: u64, size: u64) -> bool {
        if self.allocated.get(&offset) != Some(&size) {
            return false;
        }
        self.allocated.remove(&offset);
        self.used -= size;

        let mut start = offset;
        let mut len = size;
        if let Some((&prev_start, &prev_len)) = self.free.range(..offset).next_back() {
            if prev_start + prev_len == offset {
                self.free.remove(&prev_start);
                start = prev_start;
                len += prev_len;
            }
        }
        let end = offset + size;
        if let Some(&next_len) = self.free.get(&end) {
            self.free.remove(&end);
            len += next_len;
        }
        self.free.insert(start, len);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks every structural invariant. Panics with a message if one fails.
    fn check_invariants(a: &RegionAllocator) {
        let free_total: u64 = a.free.values().sum();
        assert_eq!(
            free_total + a.used,
            a.capacity,
            "free + used must equal capacity"
        );
        let mut ranges: Vec<(u64, u64, &str)> = a
            .free
            .iter()
            .map(|(&s, &l)| (s, l, "free"))
            .chain(a.allocated.iter().map(|(&s, &l)| (s, l, "alloc")))
            .collect();
        ranges.sort();
        let mut cursor = 0;
        let mut prev_free_end: Option<u64> = None;
        for (start, len, kind) in ranges {
            assert_eq!(
                start, cursor,
                "gap or overlap before {kind} range at {start}"
            );
            assert!(len > 0, "zero-length range");
            if kind == "free" {
                assert_ne!(
                    prev_free_end,
                    Some(start),
                    "adjacent free ranges were not coalesced"
                );
                prev_free_end = Some(start + len);
            } else {
                prev_free_end = None;
            }
            cursor = start + len;
        }
        assert_eq!(cursor, a.capacity, "ranges do not cover the region");
    }

    #[test]
    fn alloc_then_free_restores_the_whole_region() {
        let mut a = RegionAllocator::new(1024);
        let x = a.alloc(100, 1).unwrap();
        let y = a.alloc(200, 1).unwrap();
        assert!(a.free(x, 100));
        assert!(a.free(y, 200));
        assert!(a.is_empty());
        assert_eq!(a.largest_free(), 1024);
        check_invariants(&a);
    }

    #[test]
    fn allocations_respect_alignment() {
        let mut a = RegionAllocator::new(4096);
        let _ = a.alloc(3, 1).unwrap(); // offset 0, leaves 3 bytes used
        let aligned = a.alloc(10, 256).unwrap();
        assert_eq!(aligned % 256, 0);
        assert_eq!(aligned, 256);
        check_invariants(&a);
    }

    #[test]
    fn freeing_the_middle_then_neighbours_coalesces() {
        let mut a = RegionAllocator::new(300);
        let x = a.alloc(100, 1).unwrap();
        let y = a.alloc(100, 1).unwrap();
        let z = a.alloc(100, 1).unwrap();
        assert!(a.free(x, 100));
        assert!(a.free(z, 100));
        check_invariants(&a);
        assert_eq!(
            a.largest_free(),
            100,
            "x and z are separate holes until y is freed"
        );
        assert!(a.free(y, 100));
        assert_eq!(a.largest_free(), 300, "all three frees must merge");
        check_invariants(&a);
    }

    #[test]
    fn fragmentation_can_block_a_request_that_total_space_would_satisfy() {
        let mut a = RegionAllocator::new(400);
        let blocks: Vec<u64> = (0..4).map(|_| a.alloc(100, 1).unwrap()).collect();
        // Free alternating blocks: 200 bytes free in total, but in two 100-byte holes.
        assert!(a.free(blocks[0], 100));
        assert!(a.free(blocks[2], 100));
        assert_eq!(a.capacity() - a.used(), 200);
        assert_eq!(a.largest_free(), 100);
        assert!(a.alloc(150, 1).is_none(), "no single hole holds 150 bytes");
        check_invariants(&a);
    }

    #[test]
    fn best_fit_prefers_the_smallest_hole() {
        let mut a = RegionAllocator::new(1000);
        let big = a.alloc(400, 1).unwrap();
        let _keep = a.alloc(100, 1).unwrap();
        let small = a.alloc(50, 1).unwrap();
        let _tail = a.alloc(100, 1).unwrap();
        assert!(a.free(big, 400));
        assert!(a.free(small, 50));
        // Holes of 400 and 50 exist. A 40-byte request should use the 50-byte hole.
        let got = a.alloc(40, 1).unwrap();
        assert_eq!(got, small);
        check_invariants(&a);
    }

    #[test]
    fn double_free_and_foreign_free_are_rejected() {
        let mut a = RegionAllocator::new(256);
        let x = a.alloc(64, 1).unwrap();
        assert!(a.free(x, 64));
        assert!(!a.free(x, 64), "double free");
        assert!(!a.free(0, 32), "size mismatch");
        assert!(!a.free(128, 64), "never allocated");
        check_invariants(&a);
    }

    #[test]
    fn zero_size_and_bad_alignment_are_rejected() {
        let mut a = RegionAllocator::new(256);
        assert!(a.alloc(0, 1).is_none());
        assert!(a.alloc(16, 3).is_none(), "alignment must be a power of two");
        assert_eq!(a.used(), 0);
    }

    #[test]
    fn exhaustion_returns_none_and_recovers() {
        let mut a = RegionAllocator::new(128);
        let x = a.alloc(128, 1).unwrap();
        assert!(a.alloc(1, 1).is_none());
        assert!(a.free(x, 128));
        assert!(a.alloc(128, 1).is_some());
    }

    /// Deterministic stress test: random alloc/free sequences keep every invariant.
    #[test]
    fn random_workload_keeps_invariants() {
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut a = RegionAllocator::new(1 << 16);
        let mut live: Vec<(u64, u64)> = Vec::new();
        // Fewer steps under Miri, which is far slower; native runs keep the full count.
        let steps = if cfg!(miri) { 300 } else { 5000 };
        for _ in 0..steps {
            if live.is_empty() || next() % 3 != 0 {
                let size = 1 + next() % 512;
                let align = 1u64 << (next() % 7);
                if let Some(off) = a.alloc(size, align) {
                    assert_eq!(off % align, 0);
                    live.push((off, size));
                }
            } else {
                let idx = (next() as usize) % live.len();
                let (off, size) = live.swap_remove(idx);
                assert!(a.free(off, size));
            }
        }
        check_invariants(&a);
        for (off, size) in live.drain(..) {
            assert!(a.free(off, size));
        }
        assert!(a.is_empty());
        assert_eq!(a.largest_free(), 1 << 16);
    }
}
