//! Admission policy for the shared TV and GamePad indexed geometry.
use std::collections::BinaryHeap;

pub(super) const RESIDENT_VERTEX_BYTES: usize = 128 * 1024 * 1024;
pub(super) const RETIRE_BATCH_BYTES: usize = 2 * 1024 * 1024;
pub(super) type Key = (i32, i32, i32);
pub(super) type Priority = (bool, u64, Key);

pub(super) fn priority(key: Key, camera: Key, visible: bool) -> Priority {
    let axis = |a: i32, b: i32| (i64::from(a) - i64::from(b)).unsigned_abs();
    let distance = axis(key.0, camera.0)
        .saturating_pow(2)
        .saturating_add(axis(key.1, camera.1).saturating_pow(2))
        .saturating_add(axis(key.2, camera.2).saturating_pow(2));
    (!visible, distance, key)
}

/// The caller supplies its least important residents first. Evict only if
/// enough space can be recovered without sacrificing a more important mesh.
pub(super) fn victims(
    candidate: Priority,
    need: usize,
    least_important_first: impl IntoIterator<Item = (Priority, usize)>,
) -> Option<Vec<Key>> {
    if need == 0 {
        return Some(Vec::new());
    }
    let mut proposed = Vec::new();
    let mut freed = 0usize;
    for (rank, bytes) in least_important_first {
        if rank <= candidate {
            break;
        }
        proposed.push(rank.2);
        freed = freed.saturating_add(bytes);
        if freed >= need {
            return Some(proposed);
        }
    }
    None
}

/// Bound both the retry batch and the memory needed to choose it.
pub(super) fn best_retries(
    candidates: impl IntoIterator<Item = (Priority, usize)>,
) -> Vec<(Priority, usize)> {
    const RETRIES: usize = 8;
    let mut best = BinaryHeap::with_capacity(RETRIES);
    for candidate in candidates {
        if best.len() < RETRIES {
            best.push(candidate);
        } else if let Some(mut worst) = best.peek_mut() {
            if candidate < *worst {
                *worst = candidate;
            }
        }
    }
    best.into_sorted_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_batch_keeps_the_best_eight_in_priority_order() {
        let camera = (0, 0, 0);
        let candidates = (0..20)
            .rev()
            .map(|i| (priority((i, 0, 0), camera, i % 2 == 0), 256));
        let selected: Vec<_> = best_retries(candidates)
            .into_iter()
            .map(|(rank, _)| rank.2.0)
            .collect();
        assert_eq!(selected, [0, 2, 4, 6, 8, 10, 12, 14]);
    }

    #[test]
    fn visible_near_updates_evict_invisible_or_far_residents() {
        let camera = (4, 8, 3);
        let visible = priority((2, 8, 3), camera, true);
        let hidden = priority((4, 8, 3), camera, false);
        let far = priority((-5, 5, 3), camera, true);
        assert_eq!(
            victims(visible, 800, [(hidden, 700), (far, 500)]),
            Some(vec![hidden.2, far.2])
        );
        assert_eq!(victims(hidden, 1, [(far, 800)]), None);
        assert_eq!(victims(visible, 1201, [(hidden, 700), (far, 500)]), None);
    }

    #[test]
    fn lowering_residency_for_a_larger_replacement_keeps_its_better_neighbours() {
        let camera = (0, 0, 0);
        let best = priority((0, 0, 0), camera, true);
        let replacement = priority((0, 0, 1), camera, true);
        let worst = priority((3, 0, 2), camera, false);
        assert_eq!(victims(replacement, 256, [(worst, 255), (best, 256)]), None);
        assert_eq!(
            victims(replacement, 255, [(worst, 255), (best, 256)]),
            Some(vec![worst.2])
        );
    }
}
