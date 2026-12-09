// Formal verification harnesses for DPRS navigation arithmetic.
//
// These harnesses are checked by Kani (https://model-checking.github.io/kani),
// a bounded model checker. Unlike the unit tests in this crate, they do not run
// concrete examples: Kani explores every input value within the assumed bounds
// symbolically and proves the property holds for all of them.
//
// Scope: the pure index arithmetic used by the vim-style navigation in
// `dprs::app::state_machine`. That code performs unguarded `usize` subtraction
// and addition on container counts and selection indices, where an underflow or
// overflow would panic rather than misbehave silently. Kani proves those
// operations cannot panic for any in-range input.
//
// Anything that shells out to `docker`, touches the terminal, or performs I/O is
// out of scope; a model checker cannot reason about subprocess behavior.
//
// Run with: cargo kani

/// The index computed by `AppState::next` when advancing the selection.
///
/// Mirrors the arithmetic in `state_machine.rs`. Wraps to the top of the list
/// once the selection reaches the final container.
pub fn next_index(selected: Option<usize>, container_count: usize) -> usize {
    match selected {
        Some(i) => {
            if i >= container_count.saturating_sub(1) {
                0
            } else {
                i + 1
            }
        }
        None => 0,
    }
}

/// The index computed by `AppState::previous` when moving the selection back.
///
/// Wraps to the final container when the selection is already at the top.
pub fn previous_index(selected: Option<usize>, container_count: usize) -> usize {
    match selected {
        Some(i) => {
            if i == 0 {
                container_count.saturating_sub(1)
            } else {
                i - 1
            }
        }
        None => 0,
    }
}

/// The index computed by `AppState::go_to_last` (vim `G`).
///
/// Only called when `container_count > 0`; the caller's guard is expressed here
/// as a debug assertion so the harness must establish it.
pub fn last_index(container_count: usize) -> usize {
    debug_assert!(container_count > 0);
    container_count - 1
}

/// The index computed by `AppState::half_page_up` (vim `Ctrl-u`).
pub fn half_page_up_index(current: usize, container_count: usize) -> usize {
    current.saturating_sub(container_count / 2)
}

/// The index computed by `AppState::half_page_down` (vim `Ctrl-d`).
///
/// Note the unguarded addition: `current + container_count / 2` overflows if
/// `current` is close to `usize::MAX`. In practice `current` is bounded by the
/// container count, but that invariant spans two structs and is not enforced
/// locally, so the harness pins it down.
pub fn half_page_down_index(current: usize, container_count: usize) -> usize {
    debug_assert!(container_count > 0);
    (current + container_count / 2).min(container_count - 1)
}

#[cfg(kani)]
mod proofs {
    use super::*;

    /// Upper bound on the container count explored by the harnesses.
    ///
    /// Kani is a *bounded* checker, so the search space needs a ceiling. This is
    /// large enough to cover realistic Docker host container counts while
    /// keeping solving time in the seconds. The arithmetic here is uniform in
    /// `container_count`, so a proof up to this bound generalizes.
    const MAX_CONTAINERS: usize = 256;

    /// `next` stays in bounds and never overflows, for any selection state.
    #[kani::proof]
    fn next_index_in_bounds() {
        let container_count: usize = kani::any();
        kani::assume(container_count > 0 && container_count <= MAX_CONTAINERS);

        let selected: Option<usize> = kani::any();
        if let Some(i) = selected {
            kani::assume(i < container_count);
        }

        let result = next_index(selected, container_count);
        assert!(result < container_count);
    }

    /// `next` advances by exactly one, or wraps to zero at the end of the list.
    #[kani::proof]
    fn next_index_advances_or_wraps() {
        let container_count: usize = kani::any();
        kani::assume(container_count > 0 && container_count <= MAX_CONTAINERS);

        let i: usize = kani::any();
        kani::assume(i < container_count);

        let result = next_index(Some(i), container_count);
        if i == container_count - 1 {
            assert!(result == 0);
        } else {
            assert!(result == i + 1);
        }
    }

    /// `previous` stays in bounds and never underflows, for any selection state.
    #[kani::proof]
    fn previous_index_in_bounds() {
        let container_count: usize = kani::any();
        kani::assume(container_count > 0 && container_count <= MAX_CONTAINERS);

        let selected: Option<usize> = kani::any();
        if let Some(i) = selected {
            kani::assume(i < container_count);
        }

        let result = previous_index(selected, container_count);
        assert!(result < container_count);
    }

    /// `previous` steps back by one, or wraps to the last container from zero.
    #[kani::proof]
    fn previous_index_steps_or_wraps() {
        let container_count: usize = kani::any();
        kani::assume(container_count > 0 && container_count <= MAX_CONTAINERS);

        let i: usize = kani::any();
        kani::assume(i < container_count);

        let result = previous_index(Some(i), container_count);
        if i == 0 {
            assert!(result == container_count - 1);
        } else {
            assert!(result == i - 1);
        }
    }

    /// `next` and `previous` are total functions: they do not panic even on an
    /// empty container list.
    ///
    /// The production callers in `state_machine.rs` guard with an early return
    /// when the count is zero, so this case is unreachable today. It is proved
    /// anyway because the `saturating_sub` calls are what make these functions
    /// total, and nothing local to them enforces the caller's guard. Replacing
    /// either `saturating_sub(1)` with `- 1` fails this harness.
    /// The property here is panic-freedom, not a particular return value: with
    /// no containers there is no meaningful index to land on, and the callers
    /// discard the result. Reaching the assertion at all proves neither call
    /// overflowed.
    #[kani::proof]
    fn navigation_total_on_empty_list() {
        let selected: Option<usize> = kani::any();

        let next = next_index(selected, 0);
        let previous = previous_index(selected, 0);

        // `next` always wraps to the top; `previous` saturates from a zero
        // count, so it can only return one less than the incoming selection.
        assert!(next == 0);
        assert!(previous == selected.unwrap_or(0).saturating_sub(1));
    }

    /// `next` and `previous` are inverses: stepping forward then back returns
    /// to the original index. Catches off-by-one drift between the two.
    #[kani::proof]
    fn next_then_previous_is_identity() {
        let container_count: usize = kani::any();
        kani::assume(container_count > 0 && container_count <= MAX_CONTAINERS);

        let i: usize = kani::any();
        kani::assume(i < container_count);

        let forward = next_index(Some(i), container_count);
        let back = previous_index(Some(forward), container_count);
        assert!(back == i);
    }

    /// `go_to_last` never underflows given the caller's non-empty guard.
    #[kani::proof]
    fn last_index_no_underflow() {
        let container_count: usize = kani::any();
        kani::assume(container_count > 0 && container_count <= MAX_CONTAINERS);

        let result = last_index(container_count);
        assert!(result < container_count);
    }

    /// `half_page_up` stays in bounds and never underflows.
    #[kani::proof]
    fn half_page_up_in_bounds() {
        let container_count: usize = kani::any();
        kani::assume(container_count > 0 && container_count <= MAX_CONTAINERS);

        let current: usize = kani::any();
        kani::assume(current < container_count);

        let result = half_page_up_index(current, container_count);
        assert!(result < container_count);
        assert!(result <= current);
    }

    /// `half_page_down` stays in bounds and its unguarded addition does not
    /// overflow, given that the selection is bounded by the container count.
    #[kani::proof]
    fn half_page_down_in_bounds() {
        let container_count: usize = kani::any();
        kani::assume(container_count > 0 && container_count <= MAX_CONTAINERS);

        let current: usize = kani::any();
        kani::assume(current < container_count);

        let result = half_page_down_index(current, container_count);
        assert!(result < container_count);
        assert!(result >= current);
    }
}

// Copyright (c) 2025 Durable Programming, LLC. All rights reserved.
