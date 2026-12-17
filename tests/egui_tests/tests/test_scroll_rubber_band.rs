//! Rubber-banding past the edge of a [`ScrollArea`] when drag-scrolling.
//!
//! The rules and the maths are unit tested in `egui::containers::scroll_physics`.
//! This checks that they are wired up to the actual input and `ScrollArea`.

use std::sync::Arc;

use egui::mutex::Mutex;
use egui::scroll_area::{ContentDrag, DragScroll, ScrollSource, State};
use egui::{Pos2, ScrollArea, Vec2, pos2};
use egui_kittest::Harness;

/// A vertically scrollable area that fills the window,
/// returning the latest [`State`] of the scroll area after each frame.
fn harness() -> (Harness<'static>, Arc<Mutex<Option<State>>>) {
    let state = Arc::new(Mutex::new(None));
    let state_clone = Arc::clone(&state);

    let mut harness = Harness::builder()
        .with_size(Vec2::new(200.0, 200.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui(move |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            // Selectable labels would steal the drag from the scroll area:
            ui.style_mut().interaction.selectable_labels = false;
            let output = ScrollArea::vertical()
                .auto_shrink(false) // Make the whole viewport draggable, not just the content width.
                .scroll_source(ScrollSource {
                    drag: DragScroll::Always,
                    ..ScrollSource::NONE
                })
                .show(ui, |ui| {
                    for i in 0..100 {
                        ui.label(format!("Row {i}"));
                    }
                });
            *state_clone.lock() = Some(output.state);
        });

    harness.run_steps(2); // Let the scroll area measure its content.
    (harness, state)
}

fn state_of(state: &Arc<Mutex<Option<State>>>) -> State {
    state.lock().expect("ScrollArea should have been shown")
}

/// Press at `from`, move the pointer in steps to `to`, stepping the harness between each move.
fn drag(harness: &mut Harness<'_>, from: Pos2, to: Pos2, steps: usize) {
    harness.drag_at(from);
    harness.step();
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        harness.hover_at(from.lerp(to, t));
        harness.step();
    }
}

#[test]
fn dragging_past_the_top_rubber_bands_and_springs_back() {
    let (mut harness, state) = harness();
    assert_eq!(state_of(&state).unclamped_offset(), Vec2::ZERO);

    // Drag downwards from the top, i.e. past the start of the content:
    let drag_distance = 100.0;
    drag(
        &mut harness,
        pos2(100.0, 50.0),
        pos2(100.0, 50.0 + drag_distance),
        10,
    );

    let dragged = state_of(&state);
    assert!(
        dragged.unclamped_offset().y < 0.0,
        "Should be overscrolled past the top, got {}",
        dragged.unclamped_offset().y
    );
    assert!(
        -drag_distance < dragged.unclamped_offset().y,
        "Overscroll should be resisted, got {}",
        dragged.unclamped_offset().y
    );
    assert_eq!(dragged.clamped_offset(), Vec2::ZERO);
    assert_eq!(dragged.overscroll(), dragged.unclamped_offset());

    // Hold still so the pointer velocity decays to zero, then let go:
    harness.run_steps(12);
    harness.drop_at(pos2(100.0, 50.0 + drag_distance));
    harness.step();
    harness.step();
    let releasing = state_of(&state);
    assert!(
        dragged.unclamped_offset().y < releasing.unclamped_offset().y
            && releasing.unclamped_offset().y < 0.0,
        "Should be springing back towards zero, got {} -> {}",
        dragged.unclamped_offset().y,
        releasing.unclamped_offset().y
    );

    // After a while we should be back at exactly zero, and at rest:
    harness.run_steps(60);
    let settled = state_of(&state);
    assert_eq!(settled.unclamped_offset(), Vec2::ZERO);
    assert_eq!(settled.velocity(), Vec2::ZERO);
}

/// Like [`harness`], but dragged only through the returned [`ContentDrag`],
/// which is given to the next frame and then cleared.
fn content_drag_harness() -> (
    Harness<'static>,
    Arc<Mutex<Option<State>>>,
    Arc<Mutex<Option<ContentDrag>>>,
) {
    let state = Arc::new(Mutex::new(None));
    let state_clone = Arc::clone(&state);
    let drag = Arc::new(Mutex::new(None));
    let drag_clone = Arc::clone(&drag);

    let mut harness = Harness::builder()
        .with_size(Vec2::new(200.0, 200.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui(move |ui| {
            let content_drag = drag_clone.lock().take();
            let output = ScrollArea::vertical()
                .auto_shrink(false)
                .scroll_source(ScrollSource::NONE)
                .content_drag(content_drag)
                .show(ui, |ui| {
                    for i in 0..100 {
                        ui.label(format!("Row {i}"));
                    }
                });
            *state_clone.lock() = Some(output.state);
        });

    harness.run_steps(2); // Let the scroll area measure its content.
    (harness, state, drag)
}

#[test]
fn content_drag_follows_rubber_bands_and_springs_back() {
    let (mut harness, state, drag) = content_drag_harness();
    let mut send = |content_drag| {
        *drag.lock() = Some(content_drag);
        harness.step();
        state_of(&state)
    };

    // Inside the content it follows exactly:
    let inside = send(ContentDrag::Held(Vec2::new(0.0, -30.0)));
    assert_eq!(inside.unclamped_offset(), Vec2::new(0.0, 30.0));

    // Past the top it resists:
    let past = send(ContentDrag::Held(Vec2::new(0.0, 130.0)));
    assert!(-100.0 < past.overscroll().y && past.overscroll().y < 0.0);

    // Held still it stays there, and let go it springs back:
    let held = send(ContentDrag::Held(Vec2::ZERO));
    assert_eq!(held.overscroll(), past.overscroll());
    send(ContentDrag::Released(Vec2::ZERO));
    harness.run_steps(60);
    let settled = state_of(&state);
    assert_eq!(settled.unclamped_offset(), Vec2::ZERO);
    assert_eq!(settled.velocity(), Vec2::ZERO);
}

#[test]
fn content_drag_coasts_until_held() {
    let (mut harness, state, drag) = content_drag_harness();
    *drag.lock() = Some(ContentDrag::Released(Vec2::new(0.0, -600.0)));
    harness.run_steps(5);
    let coasting = state_of(&state);
    assert!(0.0 < coasting.unclamped_offset().y && 0.0 < coasting.velocity().y);

    *drag.lock() = Some(ContentDrag::Held(Vec2::ZERO));
    harness.step();
    let stopped = state_of(&state);
    assert_eq!(stopped.unclamped_offset(), coasting.unclamped_offset());
    harness.run_steps(5);
    assert_eq!(
        state_of(&state).unclamped_offset(),
        stopped.unclamped_offset()
    );
}
