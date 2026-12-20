use super::*;

fn gui() -> InGameDialog {
    InGameDialog::default()
}

#[test]
fn a_text_without_the_mark_is_shown_as_it_is() {
    let mut g = gui();
    g.f30 = (-5i32) as u32;
    g.f34 = 3;
    assert_eq!(g.dialog_text(b"Hello there."), b"Hello there.");
    // Neither count is touched.
    assert_eq!((g.f30, g.f34), ((-5i32) as u32, 3));
}

#[test]
fn the_pieces_come_one_entry_at_a_time() {
    let mut g = gui();
    assert_eq!(g.dialog_text(b"First part. ## Second part. ## Third."), b"First part.");
    // The space before each mark is dropped with it, the one after skipped.
    assert_eq!(g.text_pieces[..3], [b"First part.".to_vec(), b"Second part.".to_vec(), b"Third.".to_vec()]);
    assert_eq!((g.f30, g.f34), (2, 3));
    // The next two entries show the pieces left, whatever their own text.
    assert_eq!(g.dialog_text(b"ignored"), b"Second part.");
    assert_eq!(g.dialog_text(b"ignored ## too"), b"Third.");
    assert_eq!((g.f30, g.f34), (0, 3));
    assert_eq!(g.dialog_text(b"New text."), b"New text.");
}

#[test]
fn a_piece_that_starts_with_the_mark_fails_the_cut() {
    let mut g = gui();
    g.f34 = 5;
    assert_eq!(g.dialog_text(b"##start"), b"##start");
    assert_eq!((g.f30, g.f34), (0, 0));
}

#[test]
fn a_mark_at_the_end_ends_the_cut_and_holds() {
    let mut g = gui();
    assert_eq!(g.dialog_text(b"end##"), b"en");
    assert_eq!((g.f30, g.f34), (0, 1));
}

#[test]
fn the_three_characters_after_a_mark_start_are_skipped() {
    let mut g = gui();
    // "a##b": the piece before the mark is "" (its last character dropped) and the walk goes on
    // at the NUL, past the "b".
    assert_eq!(g.dialog_text(b"a##b"), b"");
    assert_eq!((g.f30, g.f34), (0, 1));
}

#[test]
fn a_ninth_piece_fails_the_cut_and_keeps_the_eight() {
    let mut g = gui();
    let text = b"1 ## 2 ## 3 ## 4 ## 5 ## 6 ## 7 ## 8 ## 9";
    assert_eq!(g.dialog_text(text), text);
    assert_eq!(g.f34, 8);
    assert_eq!(g.f30, 0);
    let want: Vec<Vec<u8>> = (1..=8).map(|n: u8| vec![b'0' + n]).collect();
    assert_eq!(g.text_pieces.to_vec(), want);
}

#[test]
fn eight_pieces_hold() {
    let mut g = gui();
    assert_eq!(g.dialog_text(b"1 ## 2 ## 3 ## 4 ## 5 ## 6 ## 7 ## 8"), b"1");
    assert_eq!((g.f30, g.f34), (7, 8));
    for n in 2..=8u8 {
        assert_eq!(g.dialog_text(b""), vec![b'0' + n]);
    }
    assert_eq!(g.f30, 0);
}

#[test]
fn the_text_ends_at_its_first_nul() {
    let mut g = gui();
    assert_eq!(g.dialog_text(b"plain\0## hidden"), b"plain");
    assert_eq!(g.f34, 0);
}

#[test]
fn a_slot_outside_the_eight_answers_nothing() {
    let mut g = gui();
    g.f30 = 1;
    g.f34 = 9;
    assert_eq!(g.dialog_text(b"x"), b"");
    assert_eq!((g.f30, g.f34), (1, 9));
}
