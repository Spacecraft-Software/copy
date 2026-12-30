// SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
// SPDX-License-Identifier: GPL-3.0-or-later

//! Fails when the tests are built without overflow checks, which would let them
//! pass while sizes and counts silently wrap (Standard §3.2.2).

#[test]
fn overflow_checks_are_on() {
    // Verifies: CPY-SRS-069
    let wrapped =
        std::panic::catch_unwind(|| std::hint::black_box(u8::MAX) + std::hint::black_box(1u8));
    assert!(
        wrapped.is_err(),
        "overflow checks are off in this build (Standard §3.2.2)"
    );
}
