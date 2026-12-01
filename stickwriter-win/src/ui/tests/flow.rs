// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The whole way through, and the rule that Write needs a pickable stick and a checked image.

use super::*;
use stickwriter::{Progress, Stage};

#[test]
fn the_whole_way_by_keyboard() {
    let mut s = with_disks(vec![stick(3)]);
    assert_eq!(
        s.focus(),
        Control::DiskList,
        "the list takes the focus when it has a stick"
    );
    key(&mut s, Key::Down);
    assert_eq!(s.chosen().map(|d| d.number), Some(3));
    // Tab to Continue: list, Refresh, the two images, Continue.
    for _ in 0..4 {
        key(&mut s, Key::Tab);
    }
    assert_eq!(s.focus(), Control::Continue);
    assert_eq!(
        key(&mut s, Key::Enter),
        vec![Effect::StartCheck {
            source: Source::Latest
        }]
    );
    event(
        &mut s,
        Event::Progress(Progress {
            stage: Stage::Downloading,
            done: 5,
            total: 10,
        }),
    );
    assert!(matches!(s.screen(), Screen::Checking { progress: Some(p), .. } if p.done == 5));
    event(&mut s, check_ok());
    assert_eq!(*s.screen(), Screen::Confirm);
    assert_eq!(
        s.focus(),
        Control::Cancel,
        "Cancel is the confirm's default"
    );
    key(&mut s, Key::Tab);
    assert_eq!(s.focus(), Control::Write);
    let effects = key(&mut s, Key::Space);
    assert!(
        matches!(effects.as_slice(), [Effect::StartWrite { disk }] if disk.serial == stick(3).serial)
    );
    event(
        &mut s,
        Event::Progress(Progress {
            stage: Stage::Verifying,
            done: 1,
            total: 4,
        }),
    );
    assert!(
        matches!(s.screen(), Screen::Writing { progress: Some(p), .. } if p.stage == Stage::Verifying)
    );
    event(&mut s, Event::WriteDone);
    assert_eq!(*s.screen(), Screen::Done);
    assert_eq!(s.focus(), Control::Close);
    key(&mut s, Key::ShiftTab);
    assert_eq!(
        key(&mut s, Key::Enter),
        vec![Effect::OpenLink(crate::ui::words::MANUAL_URL)]
    );
    assert_eq!(click(&mut s, Control::Close), vec![Effect::Close]);
}

#[test]
fn enter_on_the_confirm_cancels_by_default() {
    let mut s = at_confirm();
    assert_eq!(key(&mut s, Key::Enter), Vec::new(), "nothing is written");
    assert_eq!(*s.screen(), Screen::Pick);
    assert_eq!(s.chosen().map(|d| d.number), Some(3), "the choice stays");
    assert_eq!(s.focus(), Control::Continue);
    // Continue again goes straight to the confirm: the image is already checked.
    assert_eq!(key(&mut s, Key::Enter), Vec::new());
    assert_eq!(*s.screen(), Screen::Confirm);
    assert_eq!(key(&mut s, Key::Esc), Vec::new());
    assert_eq!(
        *s.screen(),
        Screen::Pick,
        "Esc on the confirm goes back too"
    );
}

#[test]
fn continue_needs_a_pickable_stick() {
    let mut s = with_disks(vec![]);
    assert!(!s.can_continue());
    assert!(!s.focus_order().contains(&Control::Continue));
    assert_eq!(click(&mut s, Control::Continue), Vec::new());
    assert_eq!(*s.screen(), Screen::Pick);
    for _ in 0..6 {
        key(&mut s, Key::Tab);
        assert_ne!(
            s.focus(),
            Control::Continue,
            "Tab never lands on a disabled Continue"
        );
    }
}

#[test]
fn write_is_not_reachable_without_the_confirm() {
    let mut s = with_disks(vec![stick(3)]);
    click(&mut s, Control::Disk(3));
    assert_eq!(
        click(&mut s, Control::Write),
        Vec::new(),
        "no Write on Pick"
    );
    click(&mut s, Control::Continue);
    assert_eq!(
        click(&mut s, Control::Write),
        Vec::new(),
        "no Write while checking"
    );
    event(
        &mut s,
        Event::CheckFailed {
            reason: "the signature is not ours".into(),
            cancelled: false,
        },
    );
    assert!(matches!(s.screen(), Screen::Failed { reason, .. } if reason.contains("signature")));
    assert_eq!(
        click(&mut s, Control::Write),
        Vec::new(),
        "no Write after a failed check"
    );
    assert_eq!(s.checked(), None);
}

#[test]
fn a_late_check_result_is_ignored_off_the_checking_screen() {
    let mut s = with_disks(vec![stick(3)]);
    assert_eq!(event(&mut s, check_ok()), Vec::new());
    assert_eq!(*s.screen(), Screen::Pick);
    assert_eq!(s.checked(), None);
    event(&mut s, Event::WriteDone);
    assert_eq!(
        *s.screen(),
        Screen::Pick,
        "a stray write result changes nothing"
    );
}

#[test]
fn a_failed_write_shows_the_reason_and_back_returns_to_pick() {
    let mut s = writing();
    event(
        &mut s,
        Event::WriteFailed {
            reason: "the stick is write-protected".into(),
            cancelled: false,
        },
    );
    let Screen::Failed { heading, reason } = s.screen().clone() else {
        panic!("failed screen")
    };
    assert_eq!(heading, crate::ui::words::WRITE_FAILED);
    assert_eq!(reason, "the stick is write-protected");
    assert_eq!(s.focus(), Control::Back);
    assert_eq!(key(&mut s, Key::Enter), vec![Effect::ListDisks]);
    assert_eq!(*s.screen(), Screen::Pick);
}

#[test]
fn esc_on_failed_goes_back_and_on_pick_or_done_closes() {
    let mut s = writing();
    event(
        &mut s,
        Event::WriteFailed {
            reason: "x".into(),
            cancelled: false,
        },
    );
    assert_eq!(key(&mut s, Key::Esc), vec![Effect::ListDisks]);
    assert_eq!(*s.screen(), Screen::Pick);
    assert_eq!(key(&mut s, Key::Esc), vec![Effect::Close]);
    let mut s = writing();
    event(&mut s, Event::WriteDone);
    assert_eq!(key(&mut s, Key::Esc), vec![Effect::Close]);
}
