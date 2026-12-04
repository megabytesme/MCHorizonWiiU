//! Experimental bounded split: shade the longest consecutive opaque span.

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Run {
    pub first_quad: u32,
    pub quad_count: u32,
    pub opaque: bool,
}

#[derive(Debug)]
pub struct Plan {
    runs: [Run; 3],
    len: usize,
}

impl Plan {
    pub fn runs(&self) -> &[Run] {
        &self.runs[..self.len]
    }
}

/// Keep the original order. Any opaque quads outside the longest span use
/// the ordinary shader, which is safe for opaque and cutout quads alike.
pub fn largest_opaque_run(
    vertices: usize,
    opaque_bit: u16,
    mut layer: impl FnMut(usize) -> u16,
) -> Option<Plan> {
    if opaque_bit == 0 || vertices == 0 || vertices % 4 != 0 {
        return None;
    }
    let quads = u32::try_from(vertices / 4).ok()?;
    let (mut start, mut length, mut best_start, mut best_length) = (0, 0, 0, 0);
    for q in 0..quads {
        let first = q as usize * 4;
        if (0..4).all(|v| layer(first + v) & opaque_bit != 0) {
            if length == 0 { start = q; }
            length += 1;
            if length > best_length { best_start = start; best_length = length; }
        } else {
            length = 0;
        }
    }
    let mut plan = Plan { runs: [Run::default(); 3], len: 0 };
    let mut push = |first_quad, quad_count, opaque| {
        if quad_count != 0 {
            plan.runs[plan.len] = Run { first_quad, quad_count, opaque };
            plan.len += 1;
        }
    };
    if best_length == 0 {
        push(0, quads, false);
    } else {
        push(0, best_start, false);
        push(best_start, best_length, true);
        push(best_start + best_length, quads - best_start - best_length, false);
    }
    Some(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhaustive_vertex_flags_preserve_coverage_and_find_longest_span() {
        for bits in 0u32..65536 {
            let plan = largest_opaque_run(16, 8, |i| if bits & (1 << i) != 0 { 8 } else { 0 }).unwrap();
            let flags: Vec<bool> = (0..4).map(|q| (0..4).all(|v| bits & (1 << (q * 4 + v)) != 0)).collect();
            let expected = flags.split(|v| !v).map(|s| s.len()).max().unwrap();
            let mut next = 0;
            let mut selected = 0;
            assert!(plan.runs().len() <= 3);
            for run in plan.runs() {
                assert_eq!(run.first_quad as usize, next);
                assert!(run.quad_count > 0);
                for _ in 0..run.quad_count {
                    if run.opaque { assert!(flags[next]); selected += 1; }
                    next += 1;
                }
            }
            assert_eq!(next, flags.len());
            assert_eq!(selected, expected);
        }
    }

    #[test]
    fn invalid_and_oversized_counts_do_not_read_input() {
        assert!(largest_opaque_run(0, 8, |_| panic!()).is_none());
        assert!(largest_opaque_run(7, 8, |_| panic!()).is_none());
        assert!(largest_opaque_run(8, 0, |_| panic!()).is_none());
        #[cfg(target_pointer_width = "64")]
        assert!(largest_opaque_run((u32::MAX as usize + 1) * 4, 8, |_| panic!()).is_none());
    }

    #[test]
    fn fragmented_input_still_has_a_bounded_plan() {
        let plan = largest_opaque_run(80 * 4, 8, |i| if i / 4 % 2 == 0 { 8 } else { 0 }).unwrap();
        assert_eq!(plan.runs(), [
            Run { first_quad: 0, quad_count: 1, opaque: true },
            Run { first_quad: 1, quad_count: 79, opaque: false },
        ]);
    }
}
