#[path = "ordered_runs.rs"]
mod ordered;

#[test]
fn every_four_quad_vertex_flag_pattern_preserves_order_and_classification() {
    for bits in 0u32..65536 {
        let plan = ordered::ordered_runs(16, 8, |i| if bits & (1 << i) != 0 { 8 } else { 0 })
            .unwrap();
        let mut next = 0usize;
        for run in plan.runs() {
            assert_eq!(run.first_quad as usize, next);
            for _ in 0..run.quad_count {
                let opaque = (0..4).all(|v| bits & (1 << (next * 4 + v)) != 0);
                assert_eq!(run.opaque, opaque);
                next += 1;
            }
        }
        assert_eq!(next, 4);
    }
}

#[test]
#[cfg(target_pointer_width = "64")]
fn oversized_count_does_not_read_the_source() {
    let vertices = (u32::MAX as usize + 1) * 4;
    assert!(ordered::ordered_runs(vertices, 8, |_| panic!("unexpected read")).is_none());
}
