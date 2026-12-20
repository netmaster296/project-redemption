//! CGuiInGame's three message buffers, the logs the messages screen shows:
//!
//! An entry is 0x10 bytes: a CExoString and, for the feedback and combat buffers, a DWORD at +8 (the save's
//! `PT_FB_MSG_TYPE` / `PT_COM_MSG_TYPE`: the CC handler passes the channel mask 0x80) and a BYTE
//! (`PT_FB_MSG_COLOR` / `PT_COM_MSG_COOR`, sic: the CC handler's flag); for the dialog buffer two CExoStrings, the
//! text at +0 and the speaker at +8. Each append does nothing for an empty text (`CExoString::operator!=` against ""
//! a `strcmp`: the text up to its first NUL), and a buffer holds 64 entries: when the count is above 0x3f it becomes
//! 0x3f and every entry moves down one (`e[i] = e[i + 1]`), so the oldest goes, before the new entry is stored at the
//! count and the count goes up. The texts are kept as `operator=` copies them, up to the first NUL.

/// The entries a buffer holds.
pub const CAPACITY: usize = 64;
/// LoadTableInfo's default for a saved message without a type (`ReadFieldDWORD(..., 0x10000000)`).
pub const SAVED_CHANNEL: u32 = 0x1000_0000;

/// An entry of the feedback or the combat buffer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub text: String,
    /// The DWORD at +8: the channel mask (0x80 for the CC messages).
    pub channel: u32,
    /// The BYTE : the colour (the CC handler's flag).
    pub color: u8,
}

/// An entry of the dialog buffer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DialogEntry {
    /// +0: the line.
    pub text: String,
    /// +8: who said it.
    pub speaker: String,
}

/// The in-game GUI's message buffers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MessageLog {
    messages: Vec<Entry>,
    dialog: Vec<DialogEntry>,
    combat: Vec<Entry>,
}

/// The text a CExoString holds after `operator=`: up to its first NUL.
fn c_str(text: &str) -> &str {
    text.split('\0').next().unwrap_or("")
}

/// The append's shift and store: a full buffer (a count above 0x3f) keeps its entries 1 to 63, then the new one goes
/// at the end.
fn push<T>(buffer: &mut Vec<T>, entry: T) {
    if buffer.len() > CAPACITY - 1 {
        buffer.truncate(CAPACITY);
        buffer.remove(0);
    }
    buffer.push(entry);
}

impl MessageLog {
    pub fn new() -> Self {
        MessageLog::default()
    }

    /// `CGuiInGame::AppendToMsgBuffer`: `text`, the channel and the colour on the feedback buffer.
    pub fn append_to_msg_buffer(&mut self, text: &str, channel: u32, color: u8) {
        let text = c_str(text);
        if !text.is_empty() {
            push(&mut self.messages, Entry { text: text.to_string(), channel, color });
        }
    }

    pub fn append_to_combat_buffer(&mut self, text: &str, channel: u32, color: u8) {
        let text = c_str(text);
        if !text.is_empty() {
            push(&mut self.combat, Entry { text: text.to_string(), channel, color });
        }
    }

    /// `CGuiInGame::AppendToDialogBuffer`: a line and its speaker. Only the line is tested for "".
    pub fn append_to_dialog_buffer(&mut self, text: &str, speaker: &str) {
        let text = c_str(text);
        if !text.is_empty() {
            push(&mut self.dialog, DialogEntry { text: text.to_string(), speaker: c_str(speaker).to_string() });
        }
    }

    /// `CGuiInGame::AppendToDialogBuffer`: a line and the client object that said it. For a line that is
    /// not "" the object is looked up (then its virtual method and that one's virtual method: its
    /// name); `name` answers that lookup, None where finds no object (nothing is added).
    pub fn append_to_dialog_buffer_object(&mut self, text: &str, id: u32, name: impl FnOnce(u32) -> Option<String>) {
        if c_str(text).is_empty() {
            return;
        }
        if let Some(speaker) = name(id) {
            self.append_to_dialog_buffer(text, &speaker);
        }
    }

    pub fn message_buffer(&self) -> &[Entry] {
        &self.messages
    }

    pub fn message_buffer_size(&self) -> u32 {
        self.messages.len() as u32
    }

    pub fn dialog_buffer(&self) -> &[DialogEntry] {
        &self.dialog
    }

    pub fn combat_buffer(&self) -> &[Entry] {
        &self.combat
    }

    /// The buffers LoadTableInfo fills from a save's party table, in its order (the feedback list, the dialog list,
    /// the combat list), each message through its append. The saved type and colour are not in `feedback` and
    /// `combat` (tsl-formats keeps the texts): they take the defaults, 0x10000000 and 0.
    pub fn from_saved<'a>(feedback: impl IntoIterator<Item = &'a str>, dialog: impl IntoIterator<Item = (&'a str, &'a str)>, combat: impl IntoIterator<Item = &'a str>) -> Self {
        let mut log = MessageLog::new();
        for text in feedback {
            log.append_to_msg_buffer(text, SAVED_CHANNEL, 0);
        }
        for (speaker, text) in dialog {
            log.append_to_dialog_buffer(text, speaker);
        }
        for text in combat {
            log.append_to_combat_buffer(text, SAVED_CHANNEL, 0);
        }
        log
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_append_skips_an_empty_text_and_keeps_the_text_to_its_first_nul() {
        let mut log = MessageLog::new();
        log.append_to_msg_buffer("", 0x80, 1);
        log.append_to_msg_buffer("\0hidden", 0x80, 1);
        assert_eq!(log.message_buffer_size(), 0);
        log.append_to_msg_buffer("one\0two", 0x80, 1);
        assert_eq!(log.message_buffer(), &[Entry { text: "one".into(), channel: 0x80, color: 1 }]);
        // The dialog form tests the line, not the speaker.
        log.append_to_dialog_buffer("", "Kreia");
        log.append_to_dialog_buffer("line", "");
        assert_eq!(log.dialog_buffer(), &[DialogEntry { text: "line".into(), speaker: String::new() }]);
        // The combat buffer is its own.
        log.append_to_combat_buffer("hit", 0x80, 0);
        assert_eq!(log.combat_buffer().len(), 1);
        assert_eq!(log.message_buffer_size(), 1);
    }

    #[test]
    fn a_full_buffer_drops_its_oldest_entry() {
        let mut log = MessageLog::new();
        for i in 0..64 {
            log.append_to_msg_buffer(&format!("m{i}"), i, i as u8);
        }
        assert_eq!(log.message_buffer_size(), 64);
        assert_eq!(log.message_buffer()[0].text, "m0");
        // Count 0x40 > 0x3f: 0x3f, entries 1..63 move down, the new one at 63, count 0x40.
        log.append_to_msg_buffer("m64", 64, 64);
        assert_eq!(log.message_buffer_size(), 64);
        assert_eq!(log.message_buffer()[0], Entry { text: "m1".into(), channel: 1, color: 1 });
        assert_eq!(log.message_buffer()[63], Entry { text: "m64".into(), channel: 64, color: 64 });
        for i in 0..200 {
            log.append_to_dialog_buffer(&format!("d{i}"), "s");
        }
        assert_eq!(log.dialog_buffer().len(), 64);
        assert_eq!(log.dialog_buffer()[0].text, "d136");
    }

    #[test]
    fn the_object_form_asks_for_the_name_only_for_a_line() {
        let mut log = MessageLog::new();
        let mut asked = Vec::new();
        log.append_to_dialog_buffer_object("", 7, |id| {
            asked.push(id);
            Some("x".into())
        });
        assert!(asked.is_empty());
        log.append_to_dialog_buffer_object("hello", 7, |_| None);
        assert!(log.dialog_buffer().is_empty());
        log.append_to_dialog_buffer_object("hello", 7, |id| Some(format!("o{id}")));
        assert_eq!(log.dialog_buffer(), &[DialogEntry { text: "hello".into(), speaker: "o7".into() }]);
    }

    #[test]
    fn a_save_refills_the_three_buffers_in_load_table_info_s_order() {
        let feedback: Vec<String> = (0..70).map(|i| format!("f{i}")).collect();
        let log = MessageLog::from_saved(feedback.iter().map(String::as_str), [("Atton", "Hm."), ("", "")], ["", "c"]);
        assert_eq!(log.message_buffer_size(), 64);
        assert_eq!(log.message_buffer()[0], Entry { text: "f6".into(), channel: SAVED_CHANNEL, color: 0 });
        assert_eq!(log.dialog_buffer(), &[DialogEntry { text: "Hm.".into(), speaker: "Atton".into() }]);
        assert_eq!(log.combat_buffer(), &[Entry { text: "c".into(), channel: SAVED_CHANNEL, color: 0 }]);
    }
}
