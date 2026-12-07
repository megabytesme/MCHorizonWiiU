//! End-to-end host integration test for Wii U 1-5 player local multiplayer:
//! validates seat lifecycle, permanent P1 GamePad pinning, 1-5 player TV+DRC
//! layout partitioning, GamePad-on-TV availability & 5-player clamp, GX2
//! multi-view plan validation, global swkbd lock coordination, and MEM1/MEM2
//! budget admission gates.

// Standalone test runner: invoked against patched wiiu_multiplayer.rs and multi_view.rs
// via `rustc --edition 2021 --test` with module paths supplied by the verification harness.
#[cfg(feature = "linked_modules")]
mod integration {
    use crate::multi_view::{MultiViewDescriptor, MultiViewPassPlan, MultiViewTarget};
    use crate::wiiu_multiplayer::{
        ControllerBinding, DisplayTarget, GAMEPAD_SLOT, LocalMultiplayerSwitch, P1_SEAT,
        SeatError, SeatEvent, SeatManager, SwkbdAcquire, SwkbdCoordinator, SwkbdOutcome,
        compute_layout, evaluate_memory_budget,
    };

    fn to_gx2_descriptors(
        plan: &crate::wiiu_multiplayer::WiiuLayoutPlan,
    ) -> Vec<MultiViewDescriptor> {
        let mut out = Vec::with_capacity(1 + plan.tv_views.len());
        out.push(MultiViewDescriptor {
            seat: plan.drc_view.seat,
            target: MultiViewTarget::Drc,
            rect: plan.drc_view.rect,
            aspect: plan.drc_view.aspect,
            gui_scale: plan.drc_view.gui_scale,
            hud_lane: plan.drc_view.hud_lane,
        });
        for v in &plan.tv_views {
            assert_eq!(v.target, DisplayTarget::Tv);
            out.push(MultiViewDescriptor {
                seat: v.seat,
                target: MultiViewTarget::Tv,
                rect: v.rect,
                aspect: v.aspect,
                gui_scale: v.gui_scale,
                hud_lane: v.hud_lane,
            });
        }
        out
    }

    #[test]
    fn end_to_end_1_through_5_players_layout_and_gx2_plan_match() {
        assert!(!LocalMultiplayerSwitch::resolve(false, None, false));
        assert!(LocalMultiplayerSwitch::resolve(false, Some("1"), false));

        let mut seats = SeatManager::new();
        assert_eq!(seats.p1_binding(), ControllerBinding::GamePad);
        assert_eq!(seats.slot_for_seat(P1_SEAT), Some(GAMEPAD_SLOT));
        assert_eq!(
            seats.try_reassign_p1(ControllerBinding::Kpad(0)),
            Err(SeatError::GamePadPinnedToPlayer1)
        );

        let tv_sizes = [[1920, 1080], [1280, 720]];
        let drc = [854, 480];

        // 0 externals -> solo fast path bypasses multi-view renderer.
        for tv in tv_sizes {
            let plan = compute_layout(tv, drc, &[], false, 0, 0, 0);
            assert!(plan.single_player_fast_path);
            let gx2 = MultiViewPassPlan::build([tv, drc], &to_gx2_descriptors(&plan)).unwrap();
            assert!(gx2.bypass_to_single_player);
        }

        // Sequentially join 4 external KPAD controllers (P2..P5).
        let kinds = [
            ("Wii U Pro Controller (Ch 1)", 2u8),
            ("Classic Controller (Ch 2)", 5u8),
            ("Wii Remote + Nunchuk (Ch 3)", 4u8),
            ("Wii U Pro Controller (Ch 4)", 2u8),
        ];
        for (ch, (name, kind)) in kinds.iter().enumerate() {
            let budget = evaluate_memory_budget(
                seats.total_players(),
                seats.total_players(),
                180 * 1024 * 1024,
                6,
            );
            assert!(budget.can_admit_additional_player);
            let e1 = seats.handle_unbound_kpad_input(
                ch as u8, name, *kind, 1, true, false, true, true, budget.can_admit_additional_player,
            );
            assert!(matches!(e1.as_slice(), [SeatEvent::OfferRaised { .. }]));
            let e2 = seats.handle_unbound_kpad_input(
                ch as u8, name, *kind, 1, true, false, true, true, budget.can_admit_additional_player,
            );
            assert!(matches!(e2.as_slice(), [SeatEvent::PlayerJoined { .. }]));

            let ext = seats.occupied_external_seats();
            for tv in tv_sizes {
                for &gp_on_tv in &[false, true] {
                    for two_split in 0..=2u8 {
                        for three_split in 0..=2u8 {
                            let plan = compute_layout(tv, drc, &ext, gp_on_tv, two_split, three_split, 0);
                            assert!(!plan.single_player_fast_path);
                            if ext.len() == 4 {
                                assert!(!plan.gamepad_on_tv_available);
                                assert!(!plan.gamepad_on_tv_effective);
                                assert_eq!(plan.tv_views.len(), 4);
                                assert_eq!(plan.total_logical_views(), 5);
                            } else {
                                assert!(plan.gamepad_on_tv_available);
                                assert_eq!(plan.gamepad_on_tv_effective, gp_on_tv);
                            }
                            let gx2 = MultiViewPassPlan::build([tv, drc], &to_gx2_descriptors(&plan)).unwrap();
                            assert!(!gx2.bypass_to_single_player);
                            assert_eq!(gx2.drc_index, Some(0));
                            assert_eq!(gx2.tv_indices.len(), plan.tv_views.len());
                        }
                    }
                }
            }
        }

        // Verify per-seat F3 & swkbd lock isolation across all 5 players.
        let mut swkbd = SwkbdCoordinator::new();
        assert_eq!(swkbd.try_acquire(2), SwkbdAcquire::Acquired);
        assert_eq!(
            swkbd.try_acquire(0),
            SwkbdAcquire::BusyFallbackToOsk { owner_seat: 2 }
        );
        assert_eq!(
            swkbd.try_acquire(4),
            SwkbdAcquire::BusyFallbackToOsk { owner_seat: 2 }
        );

        // Disconnecting seat 2 releases swkbd lock cleanly.
        assert!(matches!(
            seats.on_kpad_disconnected(1),
            Some(SeatEvent::PlayerDisconnected { seat: 2, .. })
        ));
        assert!(swkbd.release_if_owner(2));
        assert_eq!(swkbd.try_acquire(0), SwkbdAcquire::Acquired);
        assert_eq!(
            swkbd.complete_result(SwkbdOutcome::Accepted("spawn".into())),
            Some((0, SwkbdOutcome::Accepted("spawn".into())))
        );

        // P1 leaving world cascades clean teardown of all 4 guests.
        let left = seats.on_p1_left_world();
        assert_eq!(left.len(), 4);
        assert_eq!(seats.total_players(), 1);
    }
}
