// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Stopping a check or a write, and closing the window while one runs.

use super::*;
use crate::ui::words;

#[test]
fn stop_during_the_write_asks_the_core_once_then_says_the_stick_is_blank() {
    let mut s = writing();
    assert_eq!(s.focus(), Control::Cancel);
    assert_eq!(key(&mut s, Key::Esc), vec![Effect::Cancel]);
    assert!(matches!(s.screen(), Screen::Writing { stopping: true, .. }));
    assert_eq!(key(&mut s, Key::Esc), Vec::new(), "asked once");
    assert_eq!(click(&mut s, Control::Cancel), Vec::new());
    event(
        &mut s,
        Event::WriteFailed {
            reason: "stopped".into(),
            cancelled: true,
        },
    );
    let Screen::Failed { heading, reason } = s.screen().clone() else {
        panic!("failed screen")
    };
    assert_eq!(heading, words::STOPPED);
    assert!(reason.contains("blank, not half-written"), "{reason}");
}

#[test]
fn a_write_that_finishes_despite_the_stop_is_done() {
    let mut s = writing();
    click(&mut s, Control::Cancel);
    event(&mut s, Event::WriteDone);
    assert_eq!(*s.screen(), Screen::Done);
}

#[test]
fn stop_during_the_check_returns_to_pick() {
    let mut s = with_disks(vec![stick(3)]);
    click(&mut s, Control::Disk(3));
    click(&mut s, Control::Continue);
    assert_eq!(
        key(&mut s, Key::Enter),
        vec![Effect::Cancel],
        "Cancel has the focus while checking"
    );
    event(
        &mut s,
        Event::CheckFailed {
            reason: "cancelled".into(),
            cancelled: true,
        },
    );
    assert_eq!(*s.screen(), Screen::Pick);
    assert_eq!(s.checked(), None);
    assert_eq!(s.chosen().map(|d| d.number), Some(3));
}

#[test]
fn a_check_that_completes_after_the_stop_returns_to_pick() {
    let mut s = with_disks(vec![stick(3)]);
    click(&mut s, Control::Disk(3));
    click(&mut s, Control::Continue);
    key(&mut s, Key::Esc);
    event(&mut s, check_ok());
    assert_eq!(*s.screen(), Screen::Pick, "no confirm after a stop");
}

#[test]
fn closing_during_the_write_stops_it_and_closes_when_it_has_stopped() {
    let mut s = writing();
    assert_eq!(s.update(Input::CloseRequested), vec![Effect::Cancel]);
    assert_eq!(s.update(Input::CloseRequested), Vec::new(), "asked once");
    assert_eq!(
        event(
            &mut s,
            Event::WriteFailed {
                reason: "stopped".into(),
                cancelled: true
            }
        ),
        vec![Effect::Close]
    );
}

#[test]
fn closing_during_the_check_closes_when_it_ends() {
    let mut s = with_disks(vec![stick(3)]);
    click(&mut s, Control::Disk(3));
    click(&mut s, Control::Continue);
    assert_eq!(s.update(Input::CloseRequested), vec![Effect::Cancel]);
    assert_eq!(
        event(
            &mut s,
            Event::CheckFailed {
                reason: "cancelled".into(),
                cancelled: true
            }
        ),
        vec![Effect::Close]
    );
}

#[test]
fn closing_when_idle_closes_at_once() {
    let mut s = with_disks(vec![]);
    assert_eq!(s.update(Input::CloseRequested), vec![Effect::Close]);
    let mut s = at_confirm();
    assert_eq!(s.update(Input::CloseRequested), vec![Effect::Close]);
}

#[test]
fn progress_off_a_working_screen_is_ignored() {
    let mut s = with_disks(vec![]);
    let p = stickwriter::Progress {
        stage: stickwriter::Stage::Writing,
        done: 1,
        total: 2,
    };
    event(&mut s, Event::Progress(p));
    assert_eq!(*s.screen(), Screen::Pick);
}
