//! `reply=` and `reply?=` over a real conversation: 101PER's medical computer (medlog) offers five replies at once, the last
//! "Log out." which ends it. Each test needs the install and <test-saves> and passes silently without them.

use tsl_render::overlay::Overlay;

use super::conversation_window_tests::{Session, session};

const MEDCOM: u32 = 0x16b;
const FIRST: &str = "Access medical logs.";

/// The window's replies now.
fn replies(s: &Session) -> Vec<String> {
    s.ui.talk.as_ref().map(|t| t.panel.texts.clone()).unwrap_or_default()
}

/// The medical computer's conversation started, its window up and its five replies on the screen.
fn medlog(s: &mut Session) {
    s.start(MEDCOM, "medlog");
    s.update();
    for _ in 0..30 {
        s.ui.frame(1.0 / 30.0, &mut s.scene, Some(&mut s.play), false);
    }
    assert_eq!(replies(s).len(), 5, "{:?}", replies(s));
}

fn frames(s: &mut Session, n: u32) {
    for _ in 0..n {
        s.ui.frame(1.0 / 30.0, &mut s.scene, Some(&mut s.play), false);
    }
}

/// `reply?=A|B`: with the conversation up and a reply offered, the first alternative some reply holds is picked ("Log out." ends
/// the conversation: the window goes). Taken as one literal text (`|` not split), no reply holds it and the step waits its 120 s.
#[test]
fn reply_question_picks_the_first_wanted_alternative_that_is_offered() {
    let Some(mut s) = session("reply-alt") else { return };
    medlog(&mut s);
    s.ui.drive_reply_if_up("No such reply|Log out", &mut s.scene, &mut s.play).expect("the alternative that is offered is picked");
    frames(&mut s, 90);
    assert!(s.ui.talk.is_none(), "\"Log out.\" was picked: the conversation ended");
}

/// An empty alternative is any reply: the first one offered, "Access medical logs.", whose answer is another list.
#[test]
fn reply_question_with_an_empty_alternative_takes_the_first_reply() {
    let Some(mut s) = session("reply-any") else { return };
    medlog(&mut s);
    assert_eq!(replies(&s)[0], FIRST);
    s.ui.drive_reply_if_up("No such reply|", &mut s.scene, &mut s.play).expect("any reply is picked");
    frames(&mut s, 120);
    let after = replies(&s);
    assert!(s.ui.talk.is_some() && !after.is_empty() && after[0] != FIRST, "the first reply was picked: another list is up: {after:?}");
}

/// `reply?=` with no conversation up answers nothing and is no fault (a player meets a comlink call or does not).
#[test]
fn reply_question_with_no_conversation_up_is_no_fault() {
    let Some(mut s) = session("reply-none") else { return };
    assert!(s.ui.talk.is_none());
    s.ui.drive_reply_if_up("Understood|", &mut s.scene, &mut s.play).expect("nothing to answer is no fault");
    assert!(s.ui.talk.is_none(), "nothing started");
}

/// The conversation ending while `reply?=` follows it (the call read to its end, the server's dialog deleted) is no fault; the same
/// ending is a fault for `reply=`, which wanted a reply from it.
#[test]
fn the_conversation_ending_while_reply_question_follows_it_is_no_fault_but_is_one_for_reply() {
    let Some(mut s) = session("reply-ended") else { return };
    for optional in [true, false] {
        medlog(&mut s);
        // ReplyDialog's finish: the window closes at the head of the next frame.
        s.ui.sim.runner.server.dialogue.object_mut(MEDCOM).delete = 1;
        assert!(s.ui.talk.is_some(), "the window is still up when the step begins");
        let answer = s.ui.drive_reply("No such reply", optional, &mut s.scene, &mut s.play);
        if optional {
            answer.expect("the call ended: nothing left to answer");
        } else {
            let why = answer.expect_err("reply= wanted a reply and the conversation ended");
            assert!(why.contains("no conversation up (it ended"), "{why}");
        }
        assert!(s.ui.talk.is_none());
    }
}
