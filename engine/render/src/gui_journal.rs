use tsl_formats::gff::{Gff, Value};
use tsl_gui::mem::MemWorld;
use tsl_gui::snapshot::Class;
use tsl_gui::world::{Mem, Res};
use tsl_render::journal_screen::{self, Key, Op};

use crate::gui::{Controls, ResHost};
use crate::gui_menu::{self, Act, Ctx, Panel, Rows, Screen, TextBox};
use crate::gui_screens::Messages;
use crate::menu_data;

const JOURNAL_LOADS: [&str; 14] = [
    "LBL_TITLE", "LB_ITEMS", "LBL_ITEM_DESCRIPTION", "BTN_SWAPTEXT", "BTN_EXIT", "BTN_FILTER_TIME", "BTN_FILTER_NAME", "BTN_FILTER_PLANET", "BTN_MESSAGES", "LBL_BAR1", "LBL_BAR2", "LBL_BAR3", "LBL_BAR4",
    "LBL_BAR5",
];

/// The filter buttons, in the order colours them, and the value each one's 0x27 handler sets (the
/// button's : 0, 1 and 3).
const FILTERS: [(&str, i32); 3] = [("BTN_FILTER_TIME", journal_screen::BY_DATE), ("BTN_FILTER_NAME", journal_screen::BY_NAME), ("BTN_FILTER_PLANET", journal_screen::BY_PLANET)];

/// A quest as the journal lists it (an SJournalEntry): global.jrl's category for the party table's entry, the
/// text of the state it is at.
struct Quest {
    name: Vec<u8>,
    /// The name the name sort compares: the player's-language string, tokens not yet substituted.
    raw_name: Vec<u8>,
    text: Vec<u8>,
    done: bool,
    when: (i64, i64),
    priority: u32,
    planet: i32,
    /// bit 2: the entry arrived since the screen last showed it.
    new: bool,
}

pub struct Journal {
    p: Panel,
    rows: Rows,
    desc: TextBox,
    state: journal_screen::Journal,
    quests: Vec<Quest>,
    /// The messages screen the constructor makes, and whether it is up.
    messages: Messages,
    messages_up: bool,
}

impl Journal {
    /// CSWGuiInGameJournal::CSWGuiInGameJournal (0x7fae60): the messages screen first, the panel loaded, the time
    /// and planet buttons given the GUI strings 0xc5f4 and 0xc5f7, the swap button its label by the in-game GUI's
    /// completed bit (0xbff9 for the active list), the filter buttons coloured for the global filter.
    pub fn new(w: &mut MemWorld<ResHost>) -> Res<Journal> {
        let messages = Messages::new(w)?;
        let loads: Vec<(&str, u32)> = JOURNAL_LOADS.iter().map(|t| (*t, 1)).collect();
        let p = gui_menu::build(w, "journal_p", &loads)?;
        // 0x7fae60 (journal_lifted::journal): 'b' on BTN_EXIT and 'x' on BTN_MESSAGES (the 'a' on BTN_SWAPTEXT is put
        // again after its label, below, as the engine does).
        crate::gui_options::hint(w, &p, "BTN_EXIT", 0x62)?;
        crate::gui_options::hint(w, &p, "BTN_MESSAGES", 0x78)?;
        let list = p.get("LB_ITEMS").unwrap_or(0);
        if list != 0 {
            // LB_ITEMS' PROTOITEM: its border, its highlight border and pulsing (SetPulsingAlpha(1, 1
            // 0)); the rows are made like it. The list's bit 5 set.
            let proto = w.r32(list + tsl_gui::obj::listbox::PROTO)?;
            if proto != 0 {
                use tsl_gui::obj::{border, button};
                for (at, colour) in [(button::BORDER, tsl_render::gui_colours::DARK), (button::HILIGHT, gui_menu::HIGHLIGHT)] {
                    for (i, v) in colour.into_iter().enumerate() {
                        w.wf32(proto + at + border::COLOR + 4 * i as u32, v)?;
                    }
                }
                w.tcall(gui_menu::F_BORDER_SET_PULSING, proto + button::HILIGHT + border::PARAMS, &[1, 1, 0])?;
                w.reset_scratch();
            }
            w.wbits(list + tsl_gui::obj::listbox::FLAGS, tsl_gui::obj::listbox::DRAW_SCROLLBAR, tsl_gui::obj::listbox::DRAW_SCROLLBAR)?;
        }
        crate::gui_options::clear_highlight(w, &p, &["BTN_SWAPTEXT", "BTN_EXIT", "BTN_FILTER_TIME", "BTN_FILTER_NAME", "BTN_FILTER_PLANET", "BTN_MESSAGES"])?;
        for (tag, filter) in FILTERS {
            if let Some(c) = p.get(tag) {
                w.w32(c + tsl_gui::obj::control::CUSTOM, filter as u32)?;
            }
        }
        let rows = Rows::new(w, list, Class::Button, 0);
        // The description label like LBL_ITEM_DESCRIPTION's PROTOITEM, its height times GUI scale.
        let width = w.r16(w.manager + tsl_gui::obj::manager::WIDTH)? as i16;
        let desc = TextBox::like_proto(w, p.get("LBL_ITEM_DESCRIPTION").unwrap_or(0), Some(tsl_render::gui_areatrans::scale(i32::from(width))))?;
        gui_menu::set_strref(w, &p, "BTN_FILTER_TIME", 0xc5f4)?;
        gui_menu::set_strref(w, &p, "BTN_FILTER_PLANET", 0xc5f7)?;
        let state = journal_screen::Journal::default();
        gui_menu::set_strref(w, &p, "BTN_SWAPTEXT", if state.completed { 0xbffa } else { 0xbff9 })?;
        crate::gui_options::hint(w, &p, "BTN_SWAPTEXT", 0x61)?;
        let j = Journal { p, rows, desc, state, quests: Vec::new(), messages, messages_up: false };
        j.recolor(w)?;
        Ok(j)
    }

    /// : the three filter buttons in the normal colour, the one of the filter in the highlight colour.
    fn recolor(&self, w: &mut MemWorld<ResHost>) -> Res<()> {
        let marked = journal_screen::marked_filter_button(self.state.filter);
        for (i, (tag, _)) in FILTERS.iter().enumerate() {
            let colour = if marked == Some(i) { gui_menu::HIGHLIGHT } else { gui_menu::NORMAL };
            gui_menu::set_default_color(w, &self.p, tag, colour)?;
            gui_menu::set_color(w, &self.p, tag, colour)?;
        }
        Ok(())
    }

    /// virtual method's 0x29 (BTN_MESSAGES' handler sends it): the messages panel added, sent to
    /// the back and the journal behind it (AddPanel(messages, 2, 1), SendPanelToBack twice).
    pub fn show_messages(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        if self.messages_up {
            return Ok(());
        }
        let m = w.manager;
        let mp = self.messages.p.panel;
        w.tcall(gui_menu::F_ADD_PANEL, m, &[mp, 2, 1])?;
        w.tcall(gui_menu::F_SEND_PANEL_TO_BACK, m, &[mp])?;
        w.tcall(gui_menu::F_SEND_PANEL_TO_BACK, m, &[self.p.panel])?;
        w.reset_scratch();
        self.messages_up = true;
        cx.log.push("journal: messages up".into());
        self.messages.opened(w, cx)
    }

    /// The messages' virtual method closing it (0x28, 0x29, 0x2d, 0x2e, 0xdf: the panel's removal
    /// flags): back to the journal.
    fn hide_messages(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        if !self.messages_up {
            return Ok(());
        }
        let m = w.manager;
        w.tcall(gui_menu::F_REMOVE_PANEL, m, &[self.messages.p.panel])?;
        w.reset_scratch();
        self.messages_up = false;
        cx.log.push("journal: messages closed".into());
        Ok(())
    }

    fn is_messages(&self, c: u32) -> bool {
        self.messages.p.controls.iter().any(|t| t.2 == c)
    }

    /// The party table's journal entries against global.jrl: each quest's name and the text of its state (an entry
    /// with End set is a completed quest), with the category's Priority and PlanetID, in the table's order.
    fn quests(w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Vec<Quest> {
        let Some(table) = cx.runner.server.party.table.clone() else { return Vec::new() };
        let Some(gff) = w.host.res.read("global", "jrl").ok().flatten().and_then(|d| Gff::parse(&d).ok()) else { return Vec::new() };
        let Some(Value::List(categories)) = gff.root.get("Categories") else { return Vec::new() };
        let loc = |w: &mut MemWorld<ResHost>, v: Option<&Value>| -> Vec<u8> {
            match v {
                Some(Value::LocString(l)) => match l.strref {
                    Some(r) if r != u32::MAX => w.host.talk(r),
                    _ => l.strings.first().map(|t| crate::gui_dialog::bytes_of(&t.1)).unwrap_or_default(),
                },
                _ => Vec::new(),
            }
        };
        let mut out = Vec::new();
        for e in &table.journal {
            if let Some(cat) = categories.iter().find(|c| matches!(c.get("Tag"), Some(Value::String(t)) if t.eq_ignore_ascii_case(&e.plot_id))) {
                let raw_name = loc(w, cat.get("Name"));
                let (text, done) = match cat.get("EntryList") {
                    Some(Value::List(entries)) => match entries.iter().find(|x| x.get("ID").and_then(Value::as_int) == Some(e.state)) {
                        Some(x) => (loc(w, x.get("Text")), x.get("End").and_then(Value::as_int).unwrap_or(0) != 0),
                        None => (Vec::new(), false),
                    },
                    _ => (Vec::new(), false),
                };
                let priority = cat.get("Priority").and_then(Value::as_int).unwrap_or(-1) as u32;
                let planet = cat.get("PlanetID").and_then(Value::as_int).unwrap_or(-1) as i32;
                let name = menu_data::parsed(&mut w.host, &raw_name, cx.player);
                let text = menu_data::parsed(&mut w.host, &text, cx.player);
                out.push(Quest { name, raw_name, text, done, when: (e.date, e.time), priority, planet, new: false });
            } else if let Some((title, body, done, planet)) = tsl_sim::phase_a::custom_journal_entry(&e.plot_id, e.state)
                .or_else(|| tsl_render::telos_tank_golem_narrative::custom_journal_entry(&e.plot_id, e.state))
            {
                let raw_name = title.as_bytes().to_vec();
                let name = menu_data::parsed(&mut w.host, &raw_name, cx.player);
                let text = menu_data::parsed(&mut w.host, body.as_bytes(), cx.player);
                out.push(Quest { name, raw_name, text, done, when: (e.date, e.time), priority: 1, planet, new: false });
            }
        }
        out
    }

    /// : the shown list built again, in the sort order of its mode; the first row selected and described
    /// (or none selected and the description empty). Also updates LBL_TITLE with live 100% completion progress.
    fn fill(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        let completed = self.state.completed;
        let all = Self::quests(w, cx);
        let total = all.len();
        let done_count = all.iter().filter(|q| q.done).count();
        let header = if total == 0 {
            "JOURNAL".to_string()
        } else if done_count == total {
            format!("JOURNAL  -  100% COMPLETE ({done_count}/{total})")
        } else {
            let pct = (done_count * 100) / total;
            format!("JOURNAL  -  {pct}% ({done_count}/{total})")
        };
        let _ = gui_menu::set_text(w, &self.p, "LBL_TITLE", header.as_bytes());
        let shown: Vec<Quest> = all.into_iter().filter(|q| q.done == completed).collect();
        let keys: Vec<Key> = shown.iter().map(|q| Key { date: q.when.0 as u32, time: q.when.1 as u32, priority: q.priority, planet: q.planet, name: q.raw_name.clone() }).collect();
        let order = journal_screen::sort_order(&keys, self.state.shown_mode(), u32::MAX);
        let mut slots: Vec<Option<Quest>> = shown.into_iter().map(Some).collect();
        self.quests = order.into_iter().filter_map(|i| slots[i].take()).collect();
        let names: Vec<Vec<u8>> = self.quests.iter().map(|q| q.name.clone()).collect();
        self.rows.set(w, &names)?;
        if !self.quests.is_empty() {
            gui_menu::select(w, self.rows.list, 0)?;
        }
        self.describe(w, cx, 0)?;
        let listed: Vec<String> = self.quests.iter().map(|q| String::from_utf8_lossy(&q.name).into_owned()).collect();
        cx.log.push(format!("journal: {} {} quests: {}", self.quests.len(), if completed { "completed" } else { "active" }, listed.join(" | ")));
        Ok(())
    }

    /// : the description of row `i`: the planet's name and ":\n" before the state's text when the entry has a
    /// PlanetID (planetary.2da's Name, through the talk table).
    fn describe(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, i: usize) -> Res<()> {
        let Some(q) = self.quests.get(i) else { return self.desc.set(w, b"") };
        let mut text = Vec::new();
        if q.planet != -1
            && let Some(strref) = cx.tables.int(&w.host, "planetary", q.planet, "name")
            && strref >= 0
        {
            text.extend_from_slice(&w.host.talk(strref as u32));
            text.extend_from_slice(b":\n");
        }
        text.extend_from_slice(&q.text);
        self.desc.set(w, &text)
    }

    /// Carries out what the state asked.
    fn run(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, ops: Vec<Op>) -> Res<Act> {
        let mut act = Act::Done;
        for op in ops {
            match op {
                Op::ClearNew => self.quests.iter_mut().for_each(|q| q.new = false),
                Op::Rebuild => self.fill(w, cx)?,
                Op::Recolor => {
                    self.recolor(w)?;
                    cx.log.push(format!("journal: sorted by {}", ["date", "name", "priority", "planet"][self.state.filter.clamp(0, 3) as usize]));
                }
                Op::SwapLabel(strref) => gui_menu::set_strref(w, &self.p, "BTN_SWAPTEXT", strref)?,
                // The GUI sounds (PlayGuiSound) belong to the sound layer, which the menu does not drive.
                Op::Sound(_) => {}
                Op::CloseMenu => act = Act::Close,
                Op::OpenMessages => self.show_messages(w, cx)?,
                Op::NextMember => act = Act::NextMember,
                Op::ScrollDescription(event) => {
                    w.vcall(self.desc.list, 0x3c, &[event, 1])?;
                    w.reset_scratch();
                }
            }
        }
        Ok(act)
    }
}

impl Screen for Journal {
    fn panel(&self) -> &Panel {
        &self.p
    }

    fn panels(&self) -> Vec<u32> {
        if self.messages_up { vec![self.p.panel, self.messages.p.panel] } else { vec![self.p.panel] }
    }

    fn controls(&self) -> Controls {
        let mut c = self.p.controls.clone();
        if self.messages_up {
            c.extend(self.messages.p.controls.iter().cloned());
        }
        c
    }

    /// virtual method.
    fn opened(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx) -> Res<()> {
        self.hide_messages(w, cx)?;
        let ops = self.state.opened();
        self.run(w, cx, ops)?;
        Ok(())
    }

    /// The quests are the party table's, not the member's: a change of the controlled member leaves the journal and its
    /// messages screen as they are (the menu bar's refresh reaches the abilities and inventory screens only).
    fn member_changed(&mut self, _w: &mut MemWorld<ResHost>, _cx: &mut Ctx) -> Res<()> {
        Ok(())
    }

    fn input(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, event: u32) -> Res<Act> {
        // While the messages are up the journal takes no input (its virtual method returns when
        // the messages panel is in the manager's list); the messages' own handler runs.
        if self.messages_up {
            if gui_menu::closes(event) || event == 0x29 {
                self.hide_messages(w, cx)?;
                return Ok(Act::Done);
            }
            let act = self.messages.input(w, cx, event)?;
            if act == Act::Pass {
                w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, self.messages.p.panel, &[event, 1])?;
                w.reset_scratch();
            }
            // 0x2a: the sound and the next living member are the menu's.
            return Ok(if act == Act::NextLiving { act } else { Act::Done });
        }
        let ops = self.state.input(event);
        if !ops.is_empty() {
            return self.run(w, cx, ops);
        }
        if matches!(event, gui_menu::EV_UP | gui_menu::EV_DOWN) {
            w.tcall(gui_menu::F_PANEL_HANDLE_INPUT, self.p.panel, &[event, 1])?;
            w.reset_scratch();
            if let Some((i, _)) = gui_menu::selected(w, self.rows.list)? {
                self.describe(w, cx, i)?;
            }
            return Ok(Act::Done);
        }
        Ok(Act::Pass)
    }

    fn clicked(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<Act> {
        if self.messages_up {
            if self.is_messages(c) && self.messages.clicked(w, cx, c)? == Act::Close {
                self.hide_messages(w, cx)?;
            }
            return Ok(Act::Done);
        }
        let tag = self.p.tag(c).unwrap_or("").to_string();
        if let Some((_, value)) = FILTERS.iter().find(|(t, _)| *t == tag) {
            // sets the filter and the shown list's mode, recolours; the list is built again at the next
            // update, because the list's changed flag is set by the sort (the mirror's SortList): here at once.
            let mut ops = self.state.filter_button(*value);
            ops.push(Op::Rebuild);
            return self.run(w, cx, ops);
        }
        match tag.as_str() {
            "BTN_EXIT" => return Ok(Act::Close),
            "BTN_SWAPTEXT" => {
                let ops = self.state.input(0x27);
                return self.run(w, cx, ops);
            }
            "BTN_MESSAGES" => {
                let ops = self.state.input(0x29);
                return self.run(w, cx, ops);
            }
            _ => {
                if let Some(i) = self.rows.index_of(c) {
                    gui_menu::select(w, self.rows.list, i as i32)?;
                    self.describe(w, cx, i)?;
                }
            }
        }
        Ok(Act::Done)
    }

    fn hovered(&mut self, w: &mut MemWorld<ResHost>, cx: &mut Ctx, c: u32) -> Res<()> {
        if self.messages_up {
            return Ok(());
        }
        if let Some(i) = self.rows.index_of(c) {
            self.describe(w, cx, i)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod journal_flow_tests {
    use super::*;
    use tsl_gui::world::World;


}
