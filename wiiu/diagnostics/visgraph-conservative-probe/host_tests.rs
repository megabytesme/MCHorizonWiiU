#![allow(dead_code)]

pub use std::sync::atomic::AtomicU64;

pub mod fast_hash {
    pub type FxHashSet<T> = std::collections::HashSet<T>;
}

pub mod mesher {
    /// All 36 directed face pairs visible (6x6 bits).
    pub const ALL_VISIBLE: u64 = (1u64 << 36) - 1;
}

pub mod gfx {
    pub type SectionKey = (i32, i32, i32);

    pub mod occlusion;
}
