// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Choosing the stick and the image; a list that changes under the choice.

use super::*;

#[test]
fn up_and_down_move_among_pickable_sticks_only() {
    let mut s = with_disks(vec![stick(2), stick(5), stick(7)]);
    s.update(Input::Backend(Event::DisksListed(vec![
        stick(2),
        stick(5),
        stick(7),
    ])));
    key(&mut s, Key::Down);
    assert_eq!(
        s.chosen().map(|d| d.number),
        Some(2),
        "the first Down picks the first stick"
    );
    key(&mut s, Key::Down);
    key(&mut s, Key::Down);
    key(&mut s, Key::Down);
    assert_eq!(s.chosen().map(|d| d.number), Some(7), "stops at the end");
    key(&mut s, Key::Up);
    assert_eq!(s.chosen().map(|d| d.number), Some(5));
}

#[test]
fn a_too_small_stick_cannot_be_picked() {
    // After a check, the 8 GB stick is too small for the 9.1 GB image.
    let mut s = at_confirm();
    key(&mut s, Key::Esc);
    event(&mut s, Event::DisksListed(vec![small(1), stick(3)]));
    assert_eq!(click(&mut s, Control::Disk(1)), Vec::new());
    assert_eq!(s.chosen().map(|d| d.number), Some(3));
    assert!(!s.enabled(Control::Disk(1)));
    s.focus = Control::DiskList;
    key(&mut s, Key::Up);
    assert_eq!(
        s.chosen().map(|d| d.number),
        Some(3),
        "Up skips the small stick"
    );
}

#[test]
fn a_check_that_shows_the_stick_too_small_goes_back_and_says_so() {
    let mut s = with_disks(vec![small(1)]);
    click(&mut s, Control::Disk(1));
    assert!(s.can_continue(), "the size is unknown before the check");
    click(&mut s, Control::Continue);
    event(&mut s, check_ok());
    assert_eq!(*s.screen(), Screen::Pick);
    assert_eq!(s.chosen(), None);
    assert!(s.note().unwrap().contains("too small"), "{:?}", s.note());
    assert!(!s.can_continue());
}

#[test]
fn a_refresh_without_the_chosen_stick_deselects_it() {
    let mut s = with_disks(vec![stick(3), stick(4)]);
    click(&mut s, Control::Disk(3));
    assert_eq!(click(&mut s, Control::Refresh), vec![Effect::ListDisks]);
    event(&mut s, Event::DisksListed(vec![stick(4)]));
    assert_eq!(s.chosen(), None);
    assert_eq!(s.note(), Some(crate::ui::words::STICK_GONE));
    assert!(!s.can_continue());
}

#[test]
fn another_stick_at_the_same_number_is_not_the_chosen_one() {
    let mut s = with_disks(vec![stick(3)]);
    click(&mut s, Control::Disk(3));
    let mut swapped = stick(3);
    swapped.serial = "OTHER".into();
    event(&mut s, Event::DisksListed(vec![swapped]));
    assert_eq!(s.chosen(), None);
}

#[test]
fn a_stick_pulled_at_the_confirm_returns_to_pick() {
    let mut s = at_confirm();
    event(&mut s, Event::DisksListed(vec![]));
    assert_eq!(*s.screen(), Screen::Pick);
    assert_eq!(s.chosen(), None);
    assert_eq!(click(&mut s, Control::Write), Vec::new());
}

#[test]
fn a_stick_pulled_while_checking_ends_on_pick() {
    let mut s = with_disks(vec![stick(3)]);
    click(&mut s, Control::Disk(3));
    click(&mut s, Control::Continue);
    event(&mut s, Event::DisksListed(vec![]));
    assert!(
        matches!(s.screen(), Screen::Checking { .. }),
        "the check goes on"
    );
    event(&mut s, check_ok());
    assert_eq!(*s.screen(), Screen::Pick);
    assert!(
        s.checked().is_some(),
        "the image stays checked for the next stick"
    );
}

#[test]
fn the_list_does_not_change_the_running_write() {
    let mut s = writing();
    event(&mut s, Event::DisksListed(vec![]));
    assert!(matches!(s.screen(), Screen::Writing { .. }));
    assert_eq!(s.chosen().map(|d| d.number), Some(3));
}

#[test]
fn the_file_choice_asks_the_shell_and_keeps_the_answer() {
    let mut s = with_disks(vec![stick(3)]);
    assert_eq!(click(&mut s, Control::ImageFile), vec![Effect::ChooseFile]);
    event(&mut s, Event::FileChosen(None));
    assert_eq!(
        *s.source(),
        Source::Latest,
        "a cancelled dialog changes nothing"
    );
    s.focus = Control::ImageFile;
    assert_eq!(key(&mut s, Key::Space), vec![Effect::ChooseFile]);
    event(&mut s, Event::FileChosen(Some(file("rb.img"))));
    assert_eq!(*s.source(), Source::File(file("rb.img")));
    click(&mut s, Control::Disk(3));
    assert_eq!(
        click(&mut s, Control::Continue),
        vec![Effect::StartCheck {
            source: Source::File(file("rb.img"))
        }]
    );
}

#[test]
fn a_new_source_needs_a_new_check() {
    let mut s = at_confirm();
    key(&mut s, Key::Esc);
    event(&mut s, Event::FileChosen(Some(file("other.img"))));
    assert_eq!(s.checked(), None, "the check was for the download");
    assert_eq!(
        click(&mut s, Control::Continue),
        vec![Effect::StartCheck {
            source: Source::File(file("other.img"))
        }]
    );
    let mut s = at_confirm();
    key(&mut s, Key::Esc);
    click(&mut s, Control::ImageLatest);
    assert!(
        s.checked().is_some(),
        "choosing the same source again keeps its check"
    );
}

#[test]
fn up_and_down_move_between_the_image_choices() {
    let mut s = with_disks(vec![]);
    s.focus = Control::ImageLatest;
    key(&mut s, Key::Down);
    assert_eq!(s.focus(), Control::ImageFile);
    key(&mut s, Key::Down);
    assert_eq!(s.focus(), Control::ImageFile);
    key(&mut s, Key::Up);
    assert_eq!(s.focus(), Control::ImageLatest);
}

#[test]
fn listing_failure_is_shown_in_words() {
    let mut s = with_disks(vec![stick(3)]);
    click(&mut s, Control::Disk(3));
    event(
        &mut s,
        Event::DisksFailed("Windows refused to list the disks".into()),
    );
    assert_eq!(s.list_error(), Some("Windows refused to list the disks"));
    assert_eq!(s.chosen(), None);
}

#[test]
fn tab_wraps_both_ways() {
    let mut s = with_disks(vec![stick(3)]);
    assert_eq!(s.focus(), Control::DiskList);
    key(&mut s, Key::ShiftTab);
    assert_eq!(
        s.focus(),
        Control::ImageFile,
        "no Continue yet: wraps to the last enabled control"
    );
    key(&mut s, Key::Tab);
    assert_eq!(s.focus(), Control::DiskList);
}
