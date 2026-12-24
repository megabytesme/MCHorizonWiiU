//! Optional two-output cache of the exact ordinary solid draw sequence.
use super::{solid_draw_plan::SolidDraw, solid_list_census::ViewKey, SectionKey, TerrainSection};
use std::{collections::HashMap, ffi::c_void, ptr::NonNull};

pub(super) const MAX_DRAWS: usize = 174;

#[repr(C)]
pub(super) struct ListDraw {
    section: *mut c_void,
    clip_rows: *const f32,
    origin: [f32; 4],
}

#[repr(C)]
#[derive(Default)]
pub(super) struct Uses {
    queued_after: [i64; 2],
    receipt: i64,
    pub(super) recovered: u32,
    pub(super) check_when_unused: u32,
}

impl Uses {
    pub(super) fn sealed(&self, called: [bool; 2]) -> bool {
        let queued = self.queued_after.map(|floor| floor > 0);
        if self.queued_after == [0; 2] && called == [false; 2] {
            return true;
        }
        self.receipt > self.queued_after[0].max(self.queued_after[1]).max(0)
            && ((queued == called && self.queued_after.iter().all(|&floor| floor >= 0))
                || self.recovered != 0)
    }
}

unsafe extern "C" {
    fn horizon_gx2_solid_list_create() -> *mut c_void;
    fn horizon_gx2_solid_list_destroy(list: *mut c_void);
    fn horizon_gx2_solid_list_eligible(terrain: *mut c_void) -> bool;
    fn horizon_gx2_solid_list_record(
        list: *mut c_void,
        terrain: *mut c_void,
        draws: *const ListDraw,
        count: u32,
    ) -> bool;
    fn horizon_gx2_solid_list_queue(list: *const c_void, uses: *mut Uses, target: u32) -> bool;
}

struct Arena(NonNull<c_void>);
impl Drop for Arena {
    fn drop(&mut self) {
        // The synchronous host has already sealed every queued use.
        unsafe { horizon_gx2_solid_list_destroy(self.0.as_ptr()) };
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Key {
    pub(super) view: ViewKey,
    pub(super) terrain: NonNull<c_void>,
    pub(super) world_targets: NonNull<c_void>,
    pub(super) output_viewport: [u32; 4],
}

#[derive(Clone, Copy)]
pub(super) struct Counts {
    pub(super) tested: usize,
    pub(super) drawn: usize,
    pub(super) indices: usize,
}

pub(super) struct Frame {
    sequence: u32,
    keys: [Option<Key>; 2],
    pub(super) uses: *mut Uses,
    pub(super) called: [bool; 2],
    warm: [bool; 2],
}

impl Frame {
    pub(super) fn new(sequence: u32, uses: *mut Uses) -> Self {
        Self {
            sequence,
            keys: [None; 2],
            called: [false; 2],
            warm: [false; 2],
            uses,
        }
    }
}

#[derive(Default)]
struct Slot {
    recent: Option<(u32, Key)>,
    cached: Option<(Key, Counts)>,
    refused: Option<Key>,
    arena: Option<Arena>,
    allocation_failed: bool,
}

impl Slot {
    fn stable(&self, now: u32, key: Key) -> bool {
        self.recent
            .is_some_and(|(prior, existing)| prior.checked_add(1) == Some(now) && key == existing)
    }

    fn invalidate(&mut self) {
        self.recent = None;
        self.cached = None;
        self.refused = None;
    }
}

const PAIRS_PER_WINDOW: u32 = 120;
const MAX_WINDOWS: u32 = 64;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Report {
    pub(super) first: u32,
    pub(super) last: u32,
    pub(super) cold: [u32; 2],
    pub(super) warm: [u32; 2],
    pub(super) warm_both: u32,
    pub(super) min_sections: [u32; 2],
    pub(super) max_sections: [u32; 2],
}

#[derive(Default)]
struct ReplayObservation {
    window: Option<Report>,
    reported: u32,
}

impl ReplayObservation {
    fn complete_pair(&mut self, frame: &Frame, sections: [u32; 2]) -> Option<Report> {
        if self.reported >= MAX_WINDOWS {
            return None;
        }
        let sequence = frame.sequence;
        if self.window.is_some_and(|window| window.last.checked_add(1) != Some(sequence)) {
            self.window = None;
        }
        let report = self.window.get_or_insert(Report {
            first: sequence,
            last: sequence,
            cold: [0; 2],
            warm: [0; 2],
            warm_both: 0,
            min_sections: sections,
            max_sections: sections,
        });
        report.last = sequence;
        for (output, count) in sections.into_iter().enumerate() {
            report.cold[output] += u32::from(frame.called[output] && !frame.warm[output]);
            report.warm[output] += u32::from(frame.warm[output]);
            report.min_sections[output] = report.min_sections[output].min(count);
            report.max_sections[output] = report.max_sections[output].max(count);
        }
        report.warm_both += u32::from(frame.warm == [true; 2]);
        if sequence - report.first == PAIRS_PER_WINDOW - 1 {
            self.reported += 1;
            return self.window.take();
        }
        None
    }
}

#[derive(Default)]
pub(super) struct Trial {
    slots: [Slot; 2],
    scratch: Vec<ListDraw>,
    observation: ReplayObservation,
    retirement: Option<bool>,
}

impl Trial {
    pub(super) fn invalidate(&mut self) {
        for slot in &mut self.slots {
            slot.invalidate();
        }
    }

    pub(super) fn enabled(&self) -> bool {
        self.retirement != Some(false)
    }

    pub(super) fn needs_retirement_check(&self) -> bool {
        self.retirement.is_none()
    }

    pub(super) fn reset_retirement_check(&mut self) {
        self.retirement = None;
    }

    pub(super) fn finish_retirement_check(
        &mut self,
        frame: Option<&Frame>,
        complete: bool,
        uses: &Uses,
    ) -> bool {
        if self.needs_retirement_check() && complete && uses.check_when_unused != 0
            && frame.is_some_and(|pair| pair.keys.iter().all(Option::is_some))
            && uses.sealed([false; 2]) && uses.recovered == 0
        {
            let available = uses.receipt > 0;
            self.retirement = Some(available);
            return !available;
        }
        false
    }

    pub(super) fn observe(&self, frame: &mut Frame, index: usize, key: Key) -> bool {
        frame.keys[index] = Some(key);
        let slot = &self.slots[index];
        self.retirement == Some(true) && slot.stable(frame.sequence, key)
            && !slot.allocation_failed && slot.refused != Some(key)
    }

    pub(super) fn finish(
        &mut self,
        frame: Option<Frame>,
        complete: bool,
        sections: [u32; 2],
    ) -> Option<Report> {
        if let Some(frame) = frame.filter(|_| complete) {
            for (slot, key) in self.slots.iter_mut().zip(frame.keys) {
                slot.recent = key.map(|key| (frame.sequence, key));
            }
            return self.observation.complete_pair(&frame, sections);
        }
        self.invalidate();
        self.observation.window = None;
        None
    }

    pub(super) fn draw(
        &mut self,
        frame: &mut Frame,
        index: usize,
        terrain: NonNull<c_void>,
        tested: usize,
        draws: &[SolidDraw],
        sections: &HashMap<SectionKey, TerrainSection>,
    ) -> Option<(Counts, bool)> {
        if self.retirement != Some(true) {
            return None;
        }
        let key = frame.keys[index]?;
        let slot = &mut self.slots[index];
        let terrain = terrain.as_ptr();
        if !unsafe { horizon_gx2_solid_list_eligible(terrain) } || draws.is_empty() {
            slot.refused = Some(key);
            return None;
        }
        if slot.arena.is_none() {
            slot.arena = unsafe { NonNull::new(horizon_gx2_solid_list_create()) }.map(Arena);
            slot.allocation_failed = slot.arena.is_none();
        }
        let arena = slot.arena.as_ref()?.0.as_ptr();
        let (counts, warm) = match slot.cached {
            Some((cached, counts)) if cached == key => (counts, true),
            _ => {
                slot.cached = None;
                let scratch = &mut self.scratch;
                scratch.clear();
                if draws.len() > MAX_DRAWS || scratch.try_reserve_exact(draws.len()).is_err() {
                    slot.refused = Some(key);
                    return None;
                }
                let mut indices = 0;
                for draw in draws {
                    let section = sections.get(&draw.key)?.solid.as_ref()?;
                    let [x, y, z] = draw.origin.map(|value| value as f32);
                    scratch.push(ListDraw {
                        section: section.native.as_ptr(),
                        clip_rows: draw.clip.rows.as_ptr().cast(),
                        origin: [x, y, z, 0.0],
                    });
                    indices += section.vertex_count as usize / 4 * 6;
                }
                // Pointers into the ordered plan only live through this call.
                let recorded = unsafe {
                    horizon_gx2_solid_list_record(
                        arena,
                        terrain,
                        scratch.as_ptr(),
                        draws.len() as u32,
                    )
                };
                scratch.clear();
                if !recorded {
                    slot.refused = Some(key);
                    return None;
                }
                let counts = Counts {
                    tested,
                    drawn: draws.len(),
                    indices,
                };
                slot.cached = Some((key, counts));
                (counts, false)
            }
        };
        frame.called[index] =
            unsafe { horizon_gx2_solid_list_queue(arena, frame.uses, index as u32) };
        frame.warm[index] = frame.called[index] && warm;
        frame.called[index].then_some((counts, warm))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(x: f64) -> Key {
        Key {
            view: ViewKey::new(
                [x, 1.0, 2.0],
                [[1.0; 4]; 4],
                -64,
                [1280, 720],
                [0, 0, 960, 540],
                true,
            )
            .unwrap(),
            terrain: NonNull::dangling(),
            world_targets: NonNull::dangling(),
            output_viewport: [0, 0, 1280, 720],
        }
    }

    #[test]
    fn qualifies_unused_stock_pair_before_replay_and_retries_after_surface_reset() {
        let mut trial = Trial::default();
        let mut uses = Uses { check_when_unused: 1, ..Uses::default() };
        let mut first = Frame::new(20, &raw mut uses);
        assert!(!trial.observe(&mut first, 0, key(0.0)));
        assert!(!trial.finish_retirement_check(Some(&first), true, &uses));
        assert!(trial.needs_retirement_check());
        assert!(!trial.observe(&mut first, 1, key(32.0)));
        assert!(!trial.finish_retirement_check(Some(&first), false, &uses));
        assert!(trial.finish_retirement_check(Some(&first), true, &uses));
        assert!(!trial.enabled());
        trial.invalidate();
        trial.reset_retirement_check();
        assert!(trial.enabled() && trial.needs_retirement_check());
        uses.receipt = 24;
        assert!(!trial.finish_retirement_check(Some(&first), true, &uses));
        assert!(trial.enabled() && !trial.needs_retirement_check());
        trial.finish(Some(first), true, [174; 2]);
        let mut next = Frame::new(21, &raw mut uses);
        assert!(trial.observe(&mut next, 0, key(0.0)));
        assert!(trial.observe(&mut next, 1, key(32.0)));
    }

    #[test]
    fn needs_preceding_complete_output_and_exact_view() {
        let mut trial = Trial { retirement: Some(true), ..Trial::default() };
        let mut uses = Uses::default();
        let mut first = Frame::new(20, &raw mut uses);
        assert!(!trial.observe(&mut first, 0, key(0.0)));
        assert!(!trial.observe(&mut first, 1, key(32.)));
        trial.finish(Some(first), true, [0; 2]);
        let mut next = Frame::new(21, &raw mut uses);
        assert!(!trial.observe(&mut next, 0, key(-0.0)));
        assert!(trial.observe(&mut next, 1, key(32.)));
        trial.finish(Some(next), false, [0; 2]);
        let mut after = Frame::new(22, &raw mut uses);
        assert!(!trial.observe(&mut after, 1, key(32.)));
    }

    #[test]
    fn receipt_must_cover_every_observed_call() {
        let mut uses = Uses::default();
        assert!(uses.sealed([false; 2]));
        assert!(!uses.sealed([true, false]));
        uses.queued_after = [10, 15];
        uses.receipt = 15;
        assert!(!uses.sealed([true; 2]));
        uses.receipt = 16;
        assert!(uses.sealed([true; 2]));
        assert!(!uses.sealed([true, false]));
        uses.queued_after = [10, -3];
        assert!(!uses.sealed([true, false]));
        uses.recovered = 1;
        assert!(uses.sealed([true; 2]));
    }

    #[test]
    fn counts_only_retired_complete_pairs_and_resumes_across_mesh_changes() {
        let mut trial = Trial::default();
        let mut uses = Uses::default();
        let mut incomplete = Frame::new(49, &raw mut uses);
        incomplete.called = [true; 2];
        incomplete.warm = [true; 2];
        assert!(trial.finish(Some(incomplete), false, [4, 4]).is_none());
        for sequence in 50..169 {
            let mut frame = Frame::new(sequence, &raw mut uses);
            match sequence {
                51 => frame.called = [true, false],
                52 => {
                    frame.called = [true; 2];
                    frame.warm = [true, false];
                }
                _ => {}
            }
            assert!(trial.finish(Some(frame), true, [100, 174]).is_none());
            if sequence == 100 {
                trial.invalidate();
            }
        }
        let mut final_frame = Frame::new(169, &raw mut uses);
        final_frame.called = [true; 2];
        final_frame.warm = [true; 2];
        let row = trial.finish(Some(final_frame), true, [174, 100]).unwrap();
        assert_eq!((row.first, row.last), (50, 169));
        assert_eq!((row.cold, row.warm, row.warm_both), ([1, 1], [2, 1], 1));
        assert_eq!((row.min_sections, row.max_sections), ([100, 100], [174, 174]));
    }

    #[test]
    fn treats_sequence_wrap_and_holes_as_new_windows_and_caps_reports() {
        let mut observation = ReplayObservation::default();
        let mut uses = Uses::default();
        for sequence in [u32::MAX - 1, u32::MAX, 0, 1, 4] {
            assert!(observation.complete_pair(&Frame::new(sequence, &raw mut uses), [3; 2]).is_none());
        }
        assert_eq!(observation.window.unwrap().first, 4);
        for sequence in 5..(4 + PAIRS_PER_WINDOW * MAX_WINDOWS) {
            observation.complete_pair(&Frame::new(sequence, &raw mut uses), [3; 2]);
        }
        assert_eq!(observation.reported, MAX_WINDOWS);
        assert!(observation.complete_pair(&Frame::new(8000, &raw mut uses), [3; 2]).is_none());
        assert!(observation.window.is_none());
    }

    #[test]
    fn seam_invalidation_refuses_same_address_and_sequence_gap() {
        let mut trial = Trial { retirement: Some(true), ..Trial::default() };
        let mut uses = Uses::default();
        let mut first = Frame::new(3, &raw mut uses);
        assert!(!trial.observe(&mut first, 0, key(0.0)));
        trial.finish(Some(first), true, [0; 2]);
        let mut after_gap = Frame::new(5, &raw mut uses);
        assert!(!trial.observe(&mut after_gap, 0, key(0.0)));
        trial.finish(Some(after_gap), true, [0; 2]);
        trial.invalidate();
        let mut next = Frame::new(6, &raw mut uses);
        assert!(!trial.observe(&mut next, 0, key(0.0)));
    }
}
