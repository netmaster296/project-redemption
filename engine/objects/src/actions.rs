//! An object's action queue and the
//! functions that build, walk and clear it, as the game does them.

use std::collections::VecDeque;

use tsl_actions::clear::ClearNode;
use tsl_actions::field::Field;
pub use tsl_nwscript::commands::actions::{GROUP_CURRENT, GROUP_NEW, Groups};

/// OBJECT_INVALID.
pub const INVALID: u32 = 0x7f00_0000;

/// A node's parameter slots.
pub const SLOTS: usize = 13;

/// The parameter types AddActionNodeParameter gives a value.
pub mod param {
    pub const INT: u32 = 1;
    pub const FLOAT: u32 = 2;
    pub const OBJECT: u32 = 3;
    pub const STRING: u32 = 4;
    pub const SITUATION: u32 = 5;
}

/// A parameter's value: a word for an int, a float's bits or an object id (and the
/// constructor's 0 for any other type); the node's CExoString's text; the script situation `S`.
#[derive(Clone, Debug, PartialEq)]
pub enum Value<S> {
    Word(u32),
    Text(Vec<u8>),
    Situation(S),
}

impl<S> Value<S> {
    /// The word the node keeps (what a handler's memcpy copies out): a string's and a situation's are
    /// pointers, 0 here.
    pub fn word(&self) -> u32 {
        match self {
            Value::Word(w) => *w,
            _ => 0,
        }
    }
}

/// A CSWSObjectActionNode.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionNode<S> {
    /// +0.
    pub kind: u32,
    /// +4 + 4i.
    pub types: [u32; SLOTS],
    /// + 4i.
    pub values: [Value<S>; SLOTS],
    pub group: u16,
    pub count: u16,
    pub flag: u32,
}

impl<S> ActionNode<S> {
    /// CSWSObjectActionNode::CSWSObjectActionNode over a block holding `kind`, `group` and
    /// `flag` (the fields it leaves).
    pub fn new(kind: u32, group: u16, flag: u32) -> ActionNode<S> {
        ActionNode { kind, types: [0; SLOTS], values: std::array::from_fn(|_| Value::Word(0)), group, count: 0, flag }
    }

    /// Parameter `i`'s value word (the constructor's 0 past what was set).
    pub fn word(&self, i: usize) -> u32 {
        self.values.get(i).map_or(0, Value::word)
    }

    /// Parameter `i`'s text (empty for anything but a string).
    pub fn text(&self, i: usize) -> &[u8] {
        match self.values.get(i) {
            Some(Value::Text(t)) => t,
            _ => &[],
        }
    }

    /// The parameters up to the count: (type, value).
    pub fn params(&self) -> impl Iterator<Item = (u32, &Value<S>)> {
        let n = (self.count as usize).min(SLOTS);
        self.types[..n].iter().copied().zip(self.values[..n].iter())
    }

    /// What ClearAction reads of the node (tsl-actions' ClearNode): the type, and the first two
    /// values.
    pub fn clear_node(&self) -> ClearNode {
        ClearNode { kind: self.kind, clearable: self.flag, words: [self.word(0), self.word(1)] }
    }
}

/// CSWSObject::AddActionNodeParameter(node, index, type, value): the count becomes
/// `index + 1`; below 13 the type is set and, for the five types it knows, the value (an int, float
/// or object copied, a string copied into the node's own CExoString, a situation taken as it is).
/// A value that doesn't fit its type (the game would read the pointer's first word as a dword, or a
/// dword as a CExoString) is taken as the type's empty value.
pub fn add_action_node_parameter<S>(node: &mut ActionNode<S>, index: u32, kind: u32, value: Value<S>) {
    node.count = (index as u16).wrapping_add(1);
    let i = index as usize;
    if i >= SLOTS {
        return;
    }
    node.types[i] = kind;
    node.values[i] = match (kind, value) {
        (param::INT | param::FLOAT | param::OBJECT, Value::Word(w)) => Value::Word(w),
        (param::INT | param::FLOAT | param::OBJECT, _) => Value::Word(0),
        (param::STRING, Value::Text(t)) => Value::Text(t.split(|&b| b == 0).next().unwrap_or(&[]).to_vec()),
        (param::STRING, _) => Value::Text(Vec::new()),
        (param::SITUATION, v @ Value::Situation(_)) => v,
        (param::SITUATION, _) => Value::Word(0),
        // Another type: no value is written.
        _ => std::mem::replace(&mut node.values[i], Value::Word(0)),
    };
}

/// The node AddAction and AddActionToFront make: `new` (a dirty block's type, group and flag are all
/// written), the type, = 1, the group, then the parameters in order up to the first type 0.
fn made<S>(groups: &mut Groups, kind: u32, group: u16, args: Vec<(u32, Value<S>)>) -> ActionNode<S> {
    let mut node = ActionNode::new(kind, 0, 0);
    node.kind = kind;
    node.flag = 1;
    node.group = groups.take(group).0;
    for (i, (t, v)) in args.into_iter().take(SLOTS).enumerate() {
        if t == 0 {
            break;
        }
        add_action_node_parameter(&mut node, i as u32, t, v);
    }
    node
}

/// CSWSObject::AddAction(kind, group, (type, value) x 13): the node at the tail. The
/// group it got.
pub fn add_action<S>(groups: &mut Groups, queue: &mut VecDeque<ActionNode<S>>, kind: u32, group: u16, args: Vec<(u32, Value<S>)>) -> u16 {
    let node = made(groups, kind, group, args);
    let g = node.group;
    queue.push_back(node);
    count_nodes(queue);
    g
}

/// CSWSObject::AddActionToFront(kind, group, (type, value) x 13): the node at the head.
pub fn add_action_to_front<S>(groups: &mut Groups, queue: &mut VecDeque<ActionNode<S>>, kind: u32, group: u16, args: Vec<(u32, Value<S>)>) -> u16 {
    let node = made(groups, kind, group, args);
    let g = node.group;
    queue.push_front(node);
    count_nodes(queue);
    g
}

/// : the nodes counted (the count is dropped: the function has no effect).
pub fn count_nodes<S>(queue: &VecDeque<ActionNode<S>>) -> usize {
    queue.len()
}

/// as tsl-nwscript has it: whether a script sees an action type.
pub fn script_visible(kind: u32) -> bool {
    tsl_nwscript::commands::actions::script_action(kind).is_some()
}

/// : from the head, the last node of `group` whose type a script sees
/// stopping at the first node of another group once one of `group` was
/// passed: (its type as a word, its index). (0xffff, None) for an empty queue or none seen.
pub fn last_visible_in_group<S>(queue: &VecDeque<ActionNode<S>>, group: u16, visible: impl Fn(u32) -> bool) -> (u16, Option<usize>) {
    let mut out = (0xffff, None);
    let mut seen = false;
    for (i, node) in queue.iter().enumerate() {
        if node.group == group {
            seen = true;
            if visible(node.kind) {
                out = (node.kind as u16, Some(i));
            }
        } else if seen {
            break;
        }
    }
    out
}

/// : the index of the first node of the n-th group (groups counted as the queue
/// changes group from the head's); 0 is the head; None for an empty queue or fewer groups.
pub fn group_start<S>(queue: &VecDeque<ActionNode<S>>, n: u32) -> Option<usize> {
    let first = queue.front()?;
    if n == 0 {
        return Some(0);
    }
    let mut group = first.group;
    let mut changes = 0u32;
    for (i, node) in queue.iter().enumerate() {
        if node.group != group {
            group = node.group;
            changes = changes.wrapping_add(1);
        }
        if changes == n {
            return Some(i);
        }
    }
    None
}

/// CSWSObject::GetNodeById(kind): the first node of the type (the word zero-extended).
pub fn node_by_id<S>(queue: &VecDeque<ActionNode<S>>, kind: u16) -> Option<usize> {
    queue.iter().position(|n| n.kind == kind as u32)
}

/// : how many groups the queue holds (0 when empty).
pub fn group_count<S>(queue: &VecDeque<ActionNode<S>>) -> u32 {
    let Some(first) = queue.front() else { return 0 };
    let mut group = first.group;
    let mut n = 1u32;
    for node in queue {
        if node.group != group {
            group = node.group;
            n = n.wrapping_add(1);
        }
    }
    n
}

/// : every node of the group taken off, each destroyed (`destroyed` gets it).
pub fn remove_group<S>(queue: &mut VecDeque<ActionNode<S>>, group: u16, mut destroyed: impl FnMut(ActionNode<S>)) {
    let mut i = 0;
    while i < queue.len() {
        if queue[i].group == group {
            if let Some(node) = queue.remove(i) {
                destroyed(node);
            }
        } else {
            i += 1;
        }
    }
}

pub fn set_group_flag<S>(queue: &mut VecDeque<ActionNode<S>>, group: u16, value: u32) {
    for node in queue.iter_mut().filter(|n| n.group == group) {
        node.flag = value;
    }
}

/// ~CSWSObjectActionNode: up to the count, a string's value freed and a situation's
/// deleted, each
/// then 0. The situations deleted, in order. (A count past the 13 slots has the game read types
/// and values past them, from the node's tail; the standalone flow stops at the 13.)
pub fn destroy_node<S>(node: ActionNode<S>, vm: bool) -> Vec<S> {
    let mut deleted = Vec::new();
    let n = (node.count as usize).min(SLOTS);
    for (t, v) in node.types.into_iter().zip(node.values).take(n) {
        match (t, v) {
            (param::SITUATION, Value::Situation(s)) if vm => deleted.push(s),
            _ => {}
        }
    }
    deleted
}

/// What ClearAllActions reads of the object and does to it beyond its queue.
pub trait ClearAllWorld<S> {
    /// The virtual (AsSWSObject: `self_return` in every server class) is not null.
    fn is_object(&mut self) -> bool;
    /// : whether it takes commands (only 1 counts).
    fn commandable(&mut self) -> u32;
    /// The virtual ClearAction(node, head): 1 lets the node go.
    fn clear_action(&mut self, node: &ActionNode<S>, head: u32) -> u32;
    /// A node let go is destroyed (`destroy_node`).
    fn destroyed(&mut self, node: ActionNode<S>);
    /// The virtual AsSWSCreature is not null.
    fn is_creature(&mut self) -> bool;
    /// The creature's : in the player's party.
    fn party_member(&mut self) -> u32;
    /// ServerToClientObjectId of the creature's id, then CSWParty::GetIndex on the client's party:
    /// its slot, -1 for none.
    fn client_party_index(&mut self) -> i32;
    /// One of the creature's changes, where the game makes it.
    fn call(&mut self, call: ClearAllCall);
}

/// What ClearAllActions does to a creature, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearAllCall {
    ResetAtEndOfPath,
    /// A field written.
    Set(Field, u32),
    ClearAllAttacks,
    /// The client party's slot `i` gets = -1 (CClientExoApp::GetSWParty + 0x28 + 0x88 i).
    PartySlotTarget(i32),
}

/// The fields ClearAllActions writes.
pub mod field {
    use tsl_actions::field::Field;
    /// CSWSCreature : the movement state.
    pub const MOVEMENT_STATE: Field = Field::creature(0x11b0);
    /// CSWSCreature : the object it walked to.
    pub const WALKED_TO: Field = Field::creature(0x54c);
    pub const AVOIDED: Field = Field::pathing(0x254);
    pub const AVOID_POINT: [Field; 3] = [Field::pathing(0x258), Field::pathing(0x25c), Field::pathing(0x260)];
}

/// CSWSObject::ClearAllActions(combat).
pub fn clear_all_actions<S, W: ClearAllWorld<S> + ?Sized>(w: &mut W, queue: &mut VecDeque<ActionNode<S>>, combat: u32) {
    if !w.is_object() {
        return;
    }
    if w.commandable() != 1 {
        return;
    }
    let mut i = 0;
    while i < queue.len() {
        // The head is the first node still on the list: every earlier one was let go.
        let head = (i == 0) as u32;
        if w.clear_action(&queue[i], head) == 1 {
            if let Some(node) = queue.remove(i) {
                w.destroyed(node);
            }
        } else {
            i += 1;
        }
    }
    if !w.is_creature() {
        return;
    }
    w.call(ClearAllCall::ResetAtEndOfPath);
    w.call(ClearAllCall::Set(field::MOVEMENT_STATE, 1));
    w.call(ClearAllCall::Set(field::WALKED_TO, INVALID));
    w.call(ClearAllCall::Set(field::AVOIDED, INVALID));
    for f in field::AVOID_POINT {
        w.call(ClearAllCall::Set(f, 0));
    }
    if combat != 0 {
        w.call(ClearAllCall::ClearAllAttacks);
    }
    if w.party_member() != 0 {
        let slot = w.client_party_index();
        if slot != -1 {
            w.call(ClearAllCall::PartySlotTarget(slot));
        }
    }
}

/// What asks of the object.
pub trait ClearHeadWorld<S> {
    /// The virtual ClearAction(node, 1).
    fn clear_action(&mut self, node: &ActionNode<S>, head: u32) -> u32;
    fn destroyed(&mut self, node: ActionNode<S>);
}

/// : for a queue with a head, its ClearAction(head, 1); when it lets go, the head is
/// taken off (RemoveHead) and destroyed.
pub fn clear_head<S, W: ClearHeadWorld<S> + ?Sized>(w: &mut W, queue: &mut VecDeque<ActionNode<S>>) {
    let Some(head) = queue.front() else { return };
    if w.clear_action(head, 1) == 1
        && let Some(node) = queue.pop_front()
    {
        w.destroyed(node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tsl_nwscript::commands::actions::kind;

    type Node = ActionNode<u32>;

    fn args(words: &[(u32, u32)]) -> Vec<(u32, Value<u32>)> {
        words.iter().map(|&(t, w)| (t, Value::Word(w))).collect()
    }

    #[test]
    fn the_node_constructor_leaves_the_type_group_and_flag() {
        let n: Node = ActionNode::new(0xdead, 0xbeef, 0x1234);
        assert_eq!((n.kind, n.group, n.flag, n.count), (0xdead, 0xbeef, 0x1234, 0));
        assert!(n.types.iter().all(|&t| t == 0));
        assert!(n.values.iter().all(|v| *v == Value::Word(0)));
    }

    #[test]
    fn add_action_takes_groups_and_stops_at_the_first_empty_type() {
        let mut g = Groups { counter: 5, current: 2 };
        let mut q: VecDeque<Node> = VecDeque::new();
        assert_eq!(add_action(&mut g, &mut q, kind::WAIT, GROUP_NEW, args(&[(2, 1.5f32.to_bits())])), 5);
        assert_eq!(g, Groups { counter: 6, current: 5 });
        assert_eq!(add_action(&mut g, &mut q, kind::MOVE_TO_POINT, GROUP_CURRENT, args(&[(1, 7), (0, 9), (3, 11)])), 5);
        assert_eq!(add_action_to_front(&mut g, &mut q, kind::SPEAK, 0x33, Vec::new()), 0x33);
        assert_eq!(g, Groups { counter: 6, current: 5 }, "an explicit group leaves the counters");
        let kinds: Vec<u32> = q.iter().map(|n| n.kind).collect();
        assert_eq!(kinds, [kind::SPEAK, kind::WAIT, kind::MOVE_TO_POINT]);
        assert_eq!((q[2].count, q[2].types[0], q[2].word(0), q[2].types[1]), (1, 1, 7, 0), "a type 0 ends the parameters");
        assert!(q.iter().all(|n| n.flag == 1));
        // GetNewGroupId wraps 0xffff to 0.
        let mut wrap = Groups { counter: 0xfffe, current: 0 };
        let mut q2: VecDeque<Node> = VecDeque::new();
        assert_eq!(add_action(&mut wrap, &mut q2, 1, GROUP_NEW, Vec::new()), 0xfffe);
        assert_eq!(wrap.counter, 0);
    }

    #[test]
    fn parameters_of_unknown_types_keep_no_value_and_strings_are_cut_at_their_nul() {
        let mut n: Node = ActionNode::new(0, 0, 0);
        add_action_node_parameter(&mut n, 0, 7, Value::Word(99));
        add_action_node_parameter(&mut n, 1, param::STRING, Value::Text(b"abc\0def".to_vec()));
        add_action_node_parameter(&mut n, 2, param::SITUATION, Value::Situation(42));
        assert_eq!((n.count, n.types[0], n.word(0)), (3, 7, 0));
        assert_eq!(n.text(1), b"abc");
        assert_eq!(n.values[2], Value::Situation(42));
        // Past the 13 slots only the count moves; the destructor still handles the 13 slots.
        add_action_node_parameter(&mut n, 20, param::INT, Value::Word(1));
        assert_eq!(n.count, 21);
        assert_eq!(destroy_node(n.clone(), true), [42]);
        n.count = 2;
        assert_eq!(destroy_node(n.clone(), true), Vec::<u32>::new(), "a slot past the count isn't destroyed");
        n.count = 3;
        assert_eq!(destroy_node(n.clone(), true), [42]);
        assert_eq!(destroy_node(n, false), Vec::<u32>::new(), "without the VM the situation leaks");
    }

    fn queue(nodes: &[(u32, u16)]) -> VecDeque<Node> {
        nodes.iter().map(|&(k, g)| ActionNode { flag: 1, ..ActionNode::new(k, g, 0) }).collect()
    }

    #[test]
    fn the_walkers() {
        // Groups 3, 3, 4, 4, 3.
        let q = queue(&[(kind::MOVE_TO_POINT, 3), (kind::WAIT, 3), (kind::OPEN_DOOR, 4), (0x2d, 4), (kind::WAIT, 3)]);
        assert_eq!(last_visible_in_group(&q, 3, script_visible), (kind::WAIT as u16, Some(1)), "the second group-3 run is never reached");
        assert_eq!(last_visible_in_group(&q, 4, script_visible), (kind::OPEN_DOOR as u16, Some(2)));
        assert_eq!(last_visible_in_group(&q, 9, script_visible), (0xffff, None));
        assert_eq!(group_start(&q, 0), Some(0));
        assert_eq!(group_start(&q, 1), Some(2));
        assert_eq!(group_start(&q, 2), Some(4));
        assert_eq!(group_start(&q, 3), None);
        assert_eq!(group_count(&q), 3);
        assert_eq!(node_by_id(&q, kind::WAIT as u16), Some(1));
        assert_eq!(node_by_id(&q, 0x77), None);
        let empty: VecDeque<Node> = VecDeque::new();
        assert_eq!((group_count(&empty), group_start(&empty, 0), last_visible_in_group(&empty, 0, script_visible)), (0, None, (0xffff, None)));
        let mut q = q;
        set_group_flag(&mut q, 4, 0);
        assert_eq!(q.iter().map(|n| n.flag).collect::<Vec<_>>(), [1, 1, 0, 0, 1]);
        let mut gone = Vec::new();
        remove_group(&mut q, 3, |n| gone.push(n.kind));
        assert_eq!(gone, [kind::MOVE_TO_POINT, kind::WAIT, kind::WAIT]);
        assert_eq!(q.len(), 2);
    }

    /// An object for ClearAllActions: its answers, and the nodes and calls seen.
    struct Mock {
        object: bool,
        commandable: u32,
        creature: bool,
        party: u32,
        slot: i32,
        /// ClearAction lets these types go.
        lets_go: Vec<u32>,
        asked: Vec<(u32, u32)>,
        destroyed: Vec<u32>,
        calls: Vec<ClearAllCall>,
    }

    impl Mock {
        fn new() -> Mock {
            Mock { object: true, commandable: 1, creature: true, party: 0, slot: -1, lets_go: Vec::new(), asked: Vec::new(), destroyed: Vec::new(), calls: Vec::new() }
        }
    }

    impl ClearAllWorld<u32> for Mock {
        fn is_object(&mut self) -> bool {
            self.object
        }
        fn commandable(&mut self) -> u32 {
            self.commandable
        }
        fn clear_action(&mut self, node: &Node, head: u32) -> u32 {
            self.asked.push((node.kind, head));
            self.lets_go.contains(&node.kind) as u32
        }
        fn destroyed(&mut self, node: Node) {
            self.destroyed.push(node.kind);
        }
        fn is_creature(&mut self) -> bool {
            self.creature
        }
        fn party_member(&mut self) -> u32 {
            self.party
        }
        fn client_party_index(&mut self) -> i32 {
            self.slot
        }
        fn call(&mut self, call: ClearAllCall) {
            self.calls.push(call);
        }
    }

    #[test]
    fn clear_all_actions_tells_each_node_whether_it_is_the_head_now() {
        let mut w = Mock::new();
        w.lets_go = vec![1, 3];
        let mut q = queue(&[(1, 0), (2, 0), (3, 1), (1, 2)]);
        clear_all_actions(&mut w, &mut q, 0);
        // 1 goes (the head), so 2 is the head when asked; 2 stays, so 3 and the last 1 aren't.
        assert_eq!(w.asked, [(1, 1), (2, 1), (3, 0), (1, 0)]);
        assert_eq!(w.destroyed, [1, 3, 1]);
        assert_eq!(q.iter().map(|n| n.kind).collect::<Vec<_>>(), [2]);
        use field::*;
        assert_eq!(
            w.calls,
            [
                ClearAllCall::ResetAtEndOfPath,
                ClearAllCall::Set(MOVEMENT_STATE, 1),
                ClearAllCall::Set(WALKED_TO, INVALID),
                ClearAllCall::Set(AVOIDED, INVALID),
                ClearAllCall::Set(AVOID_POINT[0], 0),
                ClearAllCall::Set(AVOID_POINT[1], 0),
                ClearAllCall::Set(AVOID_POINT[2], 0),
            ]
        );
    }

    #[test]
    fn clear_all_actions_gates_and_the_creature_s_part() {
        let mut w = Mock::new();
        w.commandable = 2;
        let mut q = queue(&[(1, 0)]);
        clear_all_actions(&mut w, &mut q, 1);
        assert!(w.asked.is_empty() && w.calls.is_empty() && q.len() == 1, "only == 1 takes commands");
        let mut w = Mock::new();
        w.object = false;
        clear_all_actions(&mut w, &mut q, 1);
        assert!(w.asked.is_empty());
        // Combat and a party member in slot 2.
        let mut w = Mock::new();
        w.lets_go = vec![1];
        w.party = 1;
        w.slot = 2;
        clear_all_actions(&mut w, &mut q, 1);
        assert!(q.is_empty());
        assert_eq!(&w.calls[7..], [ClearAllCall::ClearAllAttacks, ClearAllCall::PartySlotTarget(2)]);
        // A placeable: no creature part.
        let mut w = Mock::new();
        w.creature = false;
        let mut q = queue(&[(1, 0)]);
        clear_all_actions(&mut w, &mut q, 1);
        assert!(w.calls.is_empty());
    }

    struct Head(u32, Vec<u32>);
    impl ClearHeadWorld<u32> for Head {
        fn clear_action(&mut self, _: &Node, head: u32) -> u32 {
            assert_eq!(head, 1);
            self.0
        }
        fn destroyed(&mut self, node: Node) {
            self.1.push(node.kind);
        }
    }

    #[test]
    fn clear_head_lets_the_head_go_when_clear_action_does() {
        let mut q = queue(&[(5, 0), (6, 0)]);
        let mut w = Head(0, Vec::new());
        clear_head(&mut w, &mut q);
        assert_eq!(q.len(), 2);
        w.0 = 1;
        clear_head(&mut w, &mut q);
        assert_eq!((q.len(), w.1.as_slice()), (1, &[5][..]));
    }
}
