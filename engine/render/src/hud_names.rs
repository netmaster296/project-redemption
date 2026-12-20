//! The names the action bar shows, each one of the game's functions
//! over the fields it reads:
//!
//! - : where the label and its background sit for that text
//! - CSWCCreature::CreateUsableItemEntry: the item's own text, with the equipped
//! label and the stack size.

/// The talk table's string CreateUsableItemEntry puts in parentheses for an item with the
/// equipped flag (0x9475).
pub const STR_EQUIPPED: u32 = 0x9475;

pub const MESSAGE_SECONDS: f32 = 5.0;

/// CreateUsableItemEntry's text before ParseStr: the item's name, then (when `equipped` is set
/// the string 0x9475 in parentheses) and (when the stack holds two or more) the stack size in
/// parentheses. The single unequipped item's format is, "%s " (a trailing space).
/// `stack` is the item's.
pub fn item_entry_text(name: &str, stack: i32, equipped: bool, equipped_label: &str) -> String {
    match (stack < 2, equipped) {
        (true, false) => format!("{name} "),
        (true, true) => format!("{name} ({equipped_label})"),
        (false, false) => format!("{name} ({stack})"),
        (false, true) => format!("{name} ({equipped_label}) ({stack})"),
    }
}

/// Whether CreateUsableItemEntry hands the text to ParseStr: it holds a `<` (0x3c) or a `{` (0x7b).
pub fn needs_parsing(text: &str) -> bool {
    text.contains('<') || text.contains('{')
}

/// What leaves in the label.
#[derive(Clone, Debug, PartialEq)]
pub struct NameLabel {
    pub text: String,
    pub alpha: f32,
}

/// The entry names: from the slot's list (`list` entries as (id, name, count)) the one
/// whose id is the slot's remembered one, else the first.
pub fn named_entry<T>(list: &[T], remembered: i32, id: impl Fn(&T) -> u32) -> Option<&T> {
    if remembered != -1 {
        // the game's loop keeps the last match.
        if let Some(e) = list.iter().rev().find(|e| id(e) as i32 == remembered) {
            return Some(e);
        }
    }
    list.first()
}

pub fn name_label(timer: f32, message: &str, selected: Option<(&str, i32)>) -> NameLabel {
    if timer > 0.0 {
        let fifth = (timer as f64 / 5.0) as f32;
        let alpha = if fifth < 0.5 { fifth + fifth } else { 1.0 };
        return NameLabel { text: message.to_string(), alpha };
    }
    let text = match selected {
        Some((name, count)) if count > 1 => format!("{name} ({count})"),
        Some((name, _)) => name.to_string(),
        None => String::new(),
    };
    NameLabel { text, alpha: 1.0 }
}

/// virtual method's step of the bar's message timer: unless it is exactly -1.0 it
/// runs down by the frame's time, and at 0 or below goes back to -1.0 (a NaN stays).
pub fn bar_timer_step(timer: f32, dt: f32) -> f32 {
    if timer == -1.0 {
        return timer;
    }
    let t = timer - dt;
    if t <= 0.0 { -1.0 } else { t }
}

/// extent for the label and its background: the label's own x, width, and the text's
/// ideal height as the height, with y the baseline less that height.
pub fn name_extent(label: (i32, i32, i32, i32), baseline: i32, ideal_height: i32) -> (i32, i32, i32, i32) {
    (label.0, baseline - ideal_height, label.2, ideal_height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_items_text_is_the_formats_in_expected() {
        // Stack under 2: "%s ", or "%s (%s)" with the equipped label.
        assert_eq!(item_entry_text("Medpac", 1, false, "self"), "Medpac ");
        assert_eq!(item_entry_text("Medpac", 0, true, "self"), "Medpac (self)");
        // Two or more: "%s (%d)" or "%s (%s) (%d)".
        assert_eq!(item_entry_text("Medpac", 5, false, "self"), "Medpac (5)");
        assert_eq!(item_entry_text("Medpac", 2, true, "self"), "Medpac (self) (2)");
        assert!(needs_parsing("<CUSTOM0> blade") && needs_parsing("{x}") && !needs_parsing("Medpac"));
    }

    #[test]
    fn the_entry_is_the_remembered_one_or_the_first() {
        let list = [(10u32, "a"), (20, "b"), (30, "c")];
        assert_eq!(named_entry(&list, 20, |e| e.0), Some(&(20, "b")));
        assert_eq!(named_entry(&list, 99, |e| e.0), Some(&(10, "a")));
        assert_eq!(named_entry(&list, -1, |e| e.0), Some(&(10, "a")));
        // The last match wins, as the game's loop overwrites its pointer.
        let twice = [(7u32, "a"), (7, "b")];
        assert_eq!(named_entry(&twice, 7, |e| e.0), Some(&(7, "b")));
        assert_eq!(named_entry::<(u32, &str)>(&[], 7, |e| e.0), None);
    }

    #[test]
    fn the_label_shows_the_message_then_the_name() {
        // The message: alpha 1.0 until its last half second of five (timer / 5 under 0.5 is
        // 2.5 s left), then twice the fifth.
        assert_eq!(name_label(5.0, "No", Some(("Heal", 1))), NameLabel { text: "No".into(), alpha: 1.0 });
        assert_eq!(name_label(2.5, "No", None).alpha, 1.0);
        let l = name_label(1.0, "No", None);
        assert_eq!(l.alpha, 0.4);
        assert_eq!(name_label(0.05, "No", None).alpha, ((0.05f32 as f64 / 5.0) as f32) * 2.0);
        // Without a message: the name, with the count after it above 1.
        assert_eq!(name_label(0.0, "No", Some(("Frag Grenade", 3))), NameLabel { text: "Frag Grenade (3)".into(), alpha: 1.0 });
        assert_eq!(name_label(0.0, "No", Some(("Heal", 1))).text, "Heal");
        assert_eq!(name_label(-1.0, "No", None).text, "");
        // A timer that isn't above 0 (a NaN too) is no message.
        assert_eq!(name_label(f32::NAN, "No", Some(("Heal", 0))).text, "Heal");
    }

    #[test]
    fn the_bar_timer_runs_down_to_minus_one() {
        assert_eq!(bar_timer_step(-1.0, 0.5), -1.0);
        assert_eq!(bar_timer_step(5.0, 0.5), 4.5);
        assert_eq!(bar_timer_step(0.4, 0.5), -1.0);
        assert_eq!(bar_timer_step(0.5, 0.5), -1.0);
        // Another negative runs on.
        assert_eq!(bar_timer_step(0.0, 0.0), -1.0);
        assert!(bar_timer_step(f32::NAN, 0.5).is_nan());
    }

    #[test]
    fn the_label_grows_upward_from_its_baseline() {
        assert_eq!(name_extent((10, 400, 200, 20), 450, 36), (10, 414, 200, 36));
    }
}
