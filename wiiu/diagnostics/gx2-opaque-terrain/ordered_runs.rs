//! Bounded ordered shader runs for the experimental mixed-section path.

const MAX_RUNS: usize = 16;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Run {
    pub first_quad: u32,
    pub quad_count: u32,
    pub opaque: bool,
}

#[derive(Debug)]
pub struct Plan {
    runs: [Run; MAX_RUNS],
    len: usize,
}

impl Plan {
    pub fn runs(&self) -> &[Run] {
        &self.runs[..self.len]
    }
}

/// Partition the existing quad stream without reordering it. A quad is
/// opaque only if all four vertices carry the opaque bit. An invalid or
/// excessively fragmented stream returns `None` for the stock fallback.
pub fn ordered_runs(
    vertices: usize,
    opaque_bit: u16,
    mut layer: impl FnMut(usize) -> u16,
) -> Option<Plan> {
    if opaque_bit == 0 || vertices == 0 || vertices % 4 != 0 {
        return None;
    }
    let quads = u32::try_from(vertices / 4).ok()?;
    let mut plan = Plan { runs: [Run::default(); MAX_RUNS], len: 0 };
    for q in 0..quads {
        let first = q as usize * 4;
        let opaque = (0..4).all(|v| layer(first + v) & opaque_bit != 0);
        if plan.len != 0 && plan.runs[plan.len - 1].opaque == opaque {
            plan.runs[plan.len - 1].quad_count += 1;
        } else {
            if plan.len == MAX_RUNS {
                return None;
            }
            plan.runs[plan.len] = Run { first_quad: q, quad_count: 1, opaque };
            plan.len += 1;
        }
    }
    Some(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_four_quad_sequence_retains_order_and_coverage() {
        for bits in 0u8..16 {
            let input: Vec<u16> = (0..4)
                .flat_map(|q| [if bits & (1 << q) != 0 { 8 } else { 0 }; 4])
                .collect();
            let plan = ordered_runs(input.len(), 8, |i| input[i]).unwrap();
            let mut next = 0;
            for run in plan.runs() {
                assert_eq!(run.first_quad, next);
                assert!(run.quad_count > 0);
                for q in run.first_quad..run.first_quad + run.quad_count {
                    assert_eq!(run.opaque, bits & (1 << q) != 0);
                }
                next += run.quad_count;
            }
            assert_eq!(next, 4);
        }
    }

    #[test]
    fn mixed_vertices_are_conservatively_cutout_and_bad_input_falls_back() {
        let input = [8, 8, 0, 8, 8, 8, 8, 8];
        let plan = ordered_runs(input.len(), 8, |i| input[i]).unwrap();
        assert_eq!(plan.runs(), [Run { first_quad: 0, quad_count: 1, opaque: false },
                                 Run { first_quad: 1, quad_count: 1, opaque: true }]);
        assert!(ordered_runs(0, 8, |_| 8).is_none());
        assert!(ordered_runs(7, 8, |_| 8).is_none());
        assert!(ordered_runs(8, 0, |_| 8).is_none());
        assert!(ordered_runs(17 * 4, 8, |i| if i / 4 % 2 == 0 { 8 } else { 0 }).is_none());
    }
}
