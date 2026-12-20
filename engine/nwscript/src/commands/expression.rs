//! CSWSExpression: a listen pattern (SetListenPattern) and the test BroadcastDialog's listeners
//! run on what they hear (CSWSObject::TestListenExpression).
//!
//! - **TestString**: the text lowercased unless case-sensitive, matched along
//! the chain with a stack of the nodes passed (a type 3 node at its bottom) and each node's visit
//! count: a literal must match at the position (past the text's end it meets the NUL); `**`
//! matches nothing at its first visit and one more character at each later one, and its later
//! visit at the text's end fails the whole test; a class node at the text's end fails the whole
//! test, else matches one character of its class; an alternation takes its next (what came after
//! the `|`) at its first visit and its other branch at the second, and fails at the third; the
//! end node succeeds at the text's end. A failure pops the stack back past the literals to the
//! last other node, which is visited again from the position it saved (a class node's saved
//! position is after its character, so revisited it tests the next one). On success with
//! `keep`, the matched strings are the original text, then for each node on the stack above its
//! bottom but an alternation the original text from the previous one's position to its own.
//! - **TestListenExpression**: the object's expressions in order, the number of the
//! first whose TestString(text, 1) answers, else -1. BroadcastDialog's dialogue event takes the
//! matched strings' count as integer 0 and strings 1.. as strings 1.. (the whole text, string 0
//! is not passed).

/// A node of the parsed chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub kind: u8,
    pub next: Option<usize>,
    pub text: Vec<u8>,
    pub branch: Option<usize>,
}

/// Node types.
pub mod node {
    pub const LITERAL: u8 = 0;
    pub const ANY: u8 = 1;
    pub const ALTERNATION: u8 = 2;
    pub const BRANCH_END: u8 = 3;
    pub const SPACE: u8 = 4;
    pub const PUNCTUATION: u8 = 5;
    pub const ALPHA: u8 = 6;
    pub const DIGIT: u8 = 7;
    pub const ALPHANUMERIC: u8 = 8;
    pub const END: u8 = 9;
}

/// errors.
pub mod error {
    pub const UNOPENED_GROUP: i32 = -1000;
    pub const UNCLOSED_GROUP: i32 = -1001;
    pub const EMPTY_ALTERNATIVE: i32 = -1002;
    pub const STAR_AT_END: i32 = -1003;
    pub const UNKNOWN_CLASS: i32 = -1004;
    /// Not an answer: the game writes through a null pointer (an empty group closed after a
    /// list that has nodes) and the process faults.
    pub const NULL_SPLICE: i32 = i32::MIN;
}

/// What the destructor (and a new parse) frees, in the game's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Freed {
    Node(usize),
    /// The top list's 0xc-byte block.
    List,
}

/// What holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Chain {
    /// Never parsed (0 from the constructor): TestString answers 0.
    #[default]
    None,
    /// The chain's first node.
    Parsed(usize),
    /// Freed by a parse that then failed: the game would walk freed memory.
    Freed,
}

/// One CSWSExpression.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Expression {
    /// +0.
    pub number: i32,
    /// : the pattern last parsed (lowercased unless case-sensitive).
    pub parsed: Vec<u8>,
    pub case_sensitive: bool,
    /// and the nodes it leads to.
    pub chain: Chain,
    pub nodes: Vec<Node>,
    /// The top list's head, cursor and tail as the parse leaves them.
    pub list: [Option<usize>; 3],
}

/// A list of nodes: head, cursor, tail.
#[derive(Clone, Copy, Default)]
struct List {
    head: Option<usize>,
    cursor: Option<usize>,
    tail: Option<usize>,
}

impl Expression {
    pub fn new(number: i32) -> Expression {
        Expression { number, ..Expression::default() }
    }

    fn node(&mut self, kind: u8) -> usize {
        self.nodes.push(Node { kind, next: None, text: Vec::new(), branch: None });
        self.nodes.len() - 1
    }

    /// : `n` after the list's cursor.
    fn insert(&mut self, list: &mut List, n: usize) {
        match (list.head, list.tail) {
            (None, None) => {
                list.head = Some(n);
                list.cursor = Some(n);
                list.tail = Some(n);
            }
            _ => {
                let Some(cursor) = list.cursor else { return };
                if list.cursor == list.tail {
                    list.tail = Some(n);
                }
                self.nodes[n].next = self.nodes[cursor].next;
                self.nodes[cursor].next = Some(n);
                list.cursor = Some(n);
            }
        }
    }

    /// : the pattern parsed into the chain; 0 parsed, 1 the pattern last parsed
    /// again (nothing done), or an `error`.
    pub fn parse(&mut self, pattern: &[u8]) -> i32 {
        let end = pattern.iter().position(|&b| b == 0).unwrap_or(pattern.len());
        let pattern: Vec<u8> = if self.case_sensitive { pattern[..end].to_vec() } else { pattern[..end].to_ascii_lowercase() };
        if pattern == self.parsed {
            return 1;
        }
        if self.chain != Chain::None {
            self.chain = Chain::Freed;
        }
        self.nodes.clear();
        self.list = [None; 3];
        let special = |c: u8| matches!(c, b'*' | b'|' | b'(' | b')');
        let mut lists = vec![List::default()];
        let mut literal: Vec<u8> = Vec::new();
        let len = pattern.len();
        let mut i = 0usize;
        while i < len {
            let c = pattern[i];
            let depth = lists.len() - 1;
            match c {
                b'(' => lists.push(List::default()),
                b')' => {
                    if depth < 1 {
                        return error::UNOPENED_GROUP;
                    }
                    let inner = lists.pop().unwrap_or_default();
                    let outer = lists.last_mut().expect("the outer list");
                    if outer.head.is_none() {
                        outer.head = inner.head;
                        outer.tail = inner.tail;
                        outer.cursor = inner.tail;
                    } else if inner.tail.is_none() {
                        // `*(inner.tail + 0xc) = ...` with a null tail.
                        return error::NULL_SPLICE;
                    } else if let (Some(cursor), Some(inner_tail)) = (outer.cursor, inner.tail) {
                        self.nodes[inner_tail].next = self.nodes[cursor].next;
                        if outer.cursor == outer.tail {
                            outer.tail = inner.tail;
                        }
                        self.nodes[cursor].next = inner.head;
                        outer.cursor = inner.tail;
                    }
                }
                b'*' => {
                    i += 1;
                    if i >= len {
                        return error::STAR_AT_END;
                    }
                    let kind = match pattern[i] {
                        b'*' => node::ANY,
                        b'A' => node::ALPHANUMERIC,
                        b'a' => node::ALPHA,
                        b'n' => node::DIGIT,
                        b'p' => node::PUNCTUATION,
                        b'w' => node::SPACE,
                        _ => return error::UNKNOWN_CLASS,
                    };
                    let n = self.node(kind);
                    let mut list = lists[depth];
                    self.insert(&mut list, n);
                    lists[depth] = list;
                }
                b'|' => {
                    if lists[depth].head.is_none() {
                        return error::EMPTY_ALTERNATIVE;
                    }
                    let end_node = self.node(node::BRANCH_END);
                    let alt = self.node(node::ALTERNATION);
                    let mut list = lists[depth];
                    self.insert(&mut list, end_node);
                    self.nodes[alt].branch = list.head;
                    self.nodes[alt].next = Some(end_node);
                    list.head = Some(alt);
                    list.cursor = Some(alt);
                    lists[depth] = list;
                }
                _ => {
                    literal.push(c);
                    if i + 1 < len && !special(pattern[i + 1]) {
                        i += 1;
                        continue;
                    }
                    let n = self.node(node::LITERAL);
                    self.nodes[n].text = std::mem::take(&mut literal);
                    let mut list = lists[depth];
                    self.insert(&mut list, n);
                    lists[depth] = list;
                }
            }
            i += 1;
        }
        if lists.len() > 1 {
            return error::UNCLOSED_GROUP;
        }
        let end_node = self.node(node::END);
        let mut top = lists[0];
        match top.tail {
            None => self.insert(&mut top, end_node),
            Some(tail) => self.nodes[tail].next = Some(end_node),
        }
        match top.head {
            Some(head) => self.chain = Chain::Parsed(head),
            None => return error::UNCLOSED_GROUP,
        }
        self.list = [top.head, top.cursor, top.tail];
        self.parsed = pattern;
        0
    }

    #[allow(clippy::result_unit_err)]
    pub fn destroy(&self) -> Result<Vec<Freed>, ()> {
        let head = match self.chain {
            Chain::None => return Ok(Vec::new()),
            Chain::Freed => return Err(()),
            Chain::Parsed(_) => self.list[0],
        };
        let mut out = Vec::new();
        let mut n = head;
        while let Some(i) = n {
            n = self.nodes[i].next;
            if self.nodes[i].kind == node::ALTERNATION {
                self.free_branch(self.nodes[i].branch, &mut out);
            }
            out.push(Freed::Node(i));
        }
        out.push(Freed::List);
        Ok(out)
    }

    /// : a branch's nodes up to its first type 3 node.
    fn free_branch(&self, mut n: Option<usize>, out: &mut Vec<Freed>) {
        while let Some(i) = n {
            if self.nodes[i].kind == node::BRANCH_END {
                return;
            }
            n = self.nodes[i].next;
            if self.nodes[i].kind == node::ALTERNATION {
                self.free_branch(self.nodes[i].branch, out);
            }
            out.push(Freed::Node(i));
        }
    }

    /// CSWSExpression::TestString on `text`: Some(matched strings) when it matches
    /// (with `keep`, the strings the game keeps; without, an empty list), None when it doesn't, and
    /// Err for a chain a failed parse freed (the game walks freed memory).
    #[allow(clippy::result_unit_err)]
    pub fn test(&self, text: &[u8], keep: bool) -> Result<Option<Vec<Vec<u8>>>, ()> {
        let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
        let original = &text[..end];
        let s: Vec<u8> = if self.case_sensitive { original.to_vec() } else { original.to_ascii_lowercase() };
        let head = match self.chain {
            Chain::None => return Ok(None),
            Chain::Freed => return Err(()),
            Chain::Parsed(h) => h,
        };
        let at = |k: usize| s.get(k).copied().unwrap_or(0);
        let len = s.len();
        let mut visits = vec![0i32; self.nodes.len()];
        let mut saved = vec![0usize; self.nodes.len()];
        // The stack's bottom is a type 3 node (None here): popping it ends the test.
        let mut stack: Vec<Option<usize>> = vec![None];
        let mut node = Some(head);
        let mut pos = 0usize;
        while let Some(n) = node {
            visits[n] += 1;
            let mut fail = false;
            let kind = self.nodes[n].kind;
            match kind {
                node::LITERAL => {
                    stack.push(Some(n));
                    let lit = &self.nodes[n].text;
                    if lit.iter().enumerate().any(|(k, &c)| at(pos + k) != c) {
                        fail = true;
                    } else {
                        pos += lit.len();
                        saved[n] = pos;
                        node = self.nodes[n].next;
                    }
                }
                node::ANY => {
                    stack.push(Some(n));
                    if pos == len && visits[n] > 1 {
                        return Ok(None);
                    }
                    if visits[n] > 1 {
                        pos += 1;
                    }
                    saved[n] = pos;
                    node = self.nodes[n].next;
                }
                node::ALTERNATION => {
                    saved[n] = pos;
                    stack.push(Some(n));
                    match visits[n] {
                        1 => node = self.nodes[n].next,
                        2 => node = self.nodes[n].branch,
                        _ => {
                            stack.pop();
                            fail = true;
                        }
                    }
                }
                node::SPACE..=node::ALPHANUMERIC => {
                    if pos == len {
                        return Ok(None);
                    }
                    stack.push(Some(n));
                    let c = at(pos);
                    let alpha = c.is_ascii_lowercase();
                    let digit = c.is_ascii_digit();
                    let ok = match kind {
                        node::ALPHA => alpha,
                        node::DIGIT => digit,
                        node::ALPHANUMERIC => alpha || digit,
                        node::SPACE => c == b' ',
                        _ => matches!(c, b'.' | b'?' | b'!'),
                    };
                    if ok {
                        pos += 1;
                        saved[n] = pos;
                        node = self.nodes[n].next;
                    } else {
                        stack.pop();
                        fail = true;
                    }
                }
                node::END => {
                    if pos == len {
                        if !keep {
                            return Ok(Some(Vec::new()));
                        }
                        let mut matched = vec![original.to_vec()];
                        let mut from = 0usize;
                        for e in stack.iter().skip(1).flatten() {
                            if self.nodes[*e].kind != node::ALTERNATION {
                                let to = saved[*e];
                                matched.push(original.get(from..to.max(from)).unwrap_or_default().to_vec());
                                from = to;
                            }
                        }
                        return Ok(Some(matched));
                    }
                    fail = true;
                }
                _ => node = self.nodes[n].next,
            }
            if fail {
                // Back past the literals to the last other node passed.
                loop {
                    let Some(top) = stack.pop() else { return Ok(None) };
                    let Some(e) = top else { return Ok(None) };
                    pos = saved[e];
                    node = Some(e);
                    if self.nodes[e].kind != node::LITERAL {
                        break;
                    }
                }
            } else if let Some(next) = node {
                visits[next] = 0;
            }
        }
        // The chain ran out without its end node.
        Ok(Some(if keep { vec![original.to_vec()] } else { Vec::new() }))
    }
}

/// over an object's expressions: the one with `number`, else a new one appended
/// then the pattern parsed into it. answer.
pub fn set_pattern(list: &mut Vec<Expression>, pattern: &[u8], number: i32) -> i32 {
    let at = match list.iter().position(|e| e.number == number) {
        Some(at) => at,
        None => {
            list.push(Expression::new(number));
            list.len() - 1
        }
    };
    list[at].parse(pattern)
}

/// CSWSObject::TestListenExpression with TestString's kept strings: the first
/// expression (in the list's order) that matches the text, its number and matched strings; Ok(None)
/// for none; Err when the test reaches a chain a failed parse freed.
#[allow(clippy::result_unit_err, clippy::type_complexity)]
pub fn test_listen(list: &[Expression], text: &[u8]) -> Result<Option<(i32, Vec<Vec<u8>>)>, ()> {
    for e in list {
        if let Some(matched) = e.test(text, true)? {
            return Ok(Some((e.number, matched)));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, text: &str) -> Option<Vec<String>> {
        let mut e = Expression::new(1);
        assert_eq!(e.parse(pattern.as_bytes()), 0, "{pattern}");
        e.test(text.as_bytes(), true).unwrap().map(|v| v.into_iter().map(|s| String::from_utf8(s).unwrap()).collect())
    }

    /// A literal matches the whole text, ignoring case; its matched strings are the text twice
    /// (BroadcastDialog's event: count 2, string 1 the text).
    #[test]
    fn literals_match_the_whole_text() {
        assert_eq!(matches("GEN_I_WAS_ATTACKED", "gen_i_was_attacked"), Some(vec!["gen_i_was_attacked".into(), "gen_i_was_attacked".into()]));
        assert_eq!(matches("GEN_I_AM_DEAD", "GEN_I_AM_DEAD2"), None);
        assert_eq!(matches("GEN_I_AM_DEAD", "GEN_I_AM"), None);
        // The original text's case is kept in the matched strings.
        assert_eq!(matches("hello", "HeLLo"), Some(vec!["HeLLo".into(), "HeLLo".into()]));
        let mut e = Expression::new(1);
        e.case_sensitive = true;
        assert_eq!(e.parse(b"Hello"), 0);
        assert_eq!(e.test(b"hello", false).unwrap(), None);
        assert!(e.test(b"Hello", false).unwrap().is_some());
    }

    /// `**` grows one character per retry; the classes take one character each.
    #[test]
    fn the_wildcards_and_classes() {
        assert_eq!(matches("hi **", "hi there"), Some(vec!["hi there".into(), "hi ".into(), "there".into()]));
        assert_eq!(matches("**", ""), Some(vec!["".into(), "".into()]));
        assert_eq!(matches("**", "abc"), Some(vec!["abc".into(), "abc".into()]));
        assert_eq!(matches("**x", "abx"), Some(vec!["abx".into(), "ab".into(), "x".into()]));
        assert_eq!(matches("*n*n", "42"), Some(vec!["42".into(), "4".into(), "2".into()]));
        assert_eq!(matches("*n", "x"), None);
        assert_eq!(matches("*a", "q"), Some(vec!["q".into(), "q".into()]));
        assert_eq!(matches("*a", "Q"), Some(vec!["Q".into(), "Q".into()]), "lowercased first");
        assert_eq!(matches("*w", " "), Some(vec![" ".into(), " ".into()]));
        assert_eq!(matches("*p*p*p", ".?!"), Some(vec![".?!".into(), ".".into(), "?".into(), "!".into()]));
        // `*A` is `*a` once the pattern is lowercased.
        assert_eq!(matches("*A", "5"), None);
        let mut e = Expression::new(1);
        e.case_sensitive = true;
        assert_eq!(e.parse(b"*A"), 0);
        assert!(e.test(b"5", false).unwrap().is_some());
        // A class at the text's end fails the whole test, as does `**` revisited there.
        assert_eq!(matches("ab*n", "ab"), None);
        assert_eq!(matches("**z", "abc"), None);
    }

    /// `|` tries what follows it first, then what came before; groups splice in place.
    #[test]
    fn alternation_and_groups() {
        assert_eq!(matches("yes|no", "no"), Some(vec!["no".into(), "no".into()]));
        assert_eq!(matches("yes|no", "yes"), Some(vec!["yes".into(), "yes".into()]));
        assert_eq!(matches("yes|no", "maybe"), None);
        assert_eq!(matches("(hi|hello) there", "hello there"), Some(vec!["hello there".into(), "hello".into(), " there".into()]));
        assert_eq!(matches("(hi|hello) there", "hi there"), Some(vec!["hi there".into(), "hi".into(), " there".into()]));
        assert_eq!(matches("a(b)c", "abc"), Some(vec!["abc".into(), "a".into(), "b".into(), "c".into()]));
    }

    /// errors, and what a failed parse leaves.
    #[test]
    fn parse_errors() {
        for (p, code) in [(")", error::UNOPENED_GROUP), ("(a", error::UNCLOSED_GROUP), ("|a", error::EMPTY_ALTERNATIVE), ("a*", error::STAR_AT_END), ("*x", error::UNKNOWN_CLASS)] {
            let mut e = Expression::new(1);
            assert_eq!(e.parse(p.as_bytes()), code, "{p}");
            // Never parsed before: stays 0, TestString answers 0.
            assert_eq!(e.test(b"a", true), Ok(None));
        }
        // A failure after a good parse leaves the chain freed (and the old pattern as the last
        // parsed: the same bad pattern is parsed, and fails, again).
        let mut e = Expression::new(1);
        assert_eq!(e.parse(b"ok"), 0);
        assert_eq!(e.parse(b"(bad"), error::UNCLOSED_GROUP);
        assert_eq!(e.test(b"ok", true), Err(()));
        assert_eq!(e.parse(b"(bad"), error::UNCLOSED_GROUP);
        // The same pattern again is not parsed again (1); an empty one never is.
        let mut e = Expression::new(1);
        assert_eq!(e.parse(b"Same"), 0);
        assert_eq!(e.parse(b"same"), 1);
        let mut empty = Expression::new(2);
        assert_eq!(empty.parse(b""), 1);
        assert_eq!(empty.test(b"", true), Ok(None));
    }

    /// An empty group closed after nodes: the game's null write, not an answer.
    #[test]
    fn an_empty_group_after_nodes_faults() {
        for p in ["a()", "x|()", "(a)()", "a(())"] {
            assert_eq!(Expression::new(1).parse(p.as_bytes()), error::NULL_SPLICE, "{p}");
        }
        // Into an empty list it is spliced as nothing: the chain is the end node alone.
        let mut e = Expression::new(1);
        assert_eq!(e.parse(b"()"), 0);
        assert_eq!(e.nodes.iter().map(|n| n.kind).collect::<Vec<_>>(), [node::END]);
        assert_eq!(e.test(b"", true), Ok(Some(vec![Vec::new()])));
        assert_eq!(e.parse(b"()a"), 0);
        assert_eq!(e.test(b"A", false), Ok(Some(Vec::new())));
    }

    /// The destructor's frees: every node once for nested
    /// alternatives; a node after a group's alternation inside an outer alternative's branch is
    /// leaked (the branch walk stops at the group's end node).
    #[test]
    fn the_destructor_frees_and_leaks_as_the_game() {
        let freed = |p: &str| {
            let mut e = Expression::new(1);
            assert_eq!(e.parse(p.as_bytes()), 0, "{p}");
            let order = e.destroy().unwrap();
            let mut nodes: Vec<usize> = order.iter().filter_map(|f| if let Freed::Node(i) = f { Some(*i) } else { None }).collect();
            assert_eq!(order.last(), Some(&Freed::List));
            let named: Vec<(u8, Vec<u8>)> = nodes.iter().map(|&i| (e.nodes[i].kind, e.nodes[i].text.clone())).collect();
            nodes.sort_unstable();
            nodes.dedup();
            assert_eq!(nodes.len(), order.len() - 1, "{p}: a node freed twice");
            (named, e.nodes.len())
        };
        let (named, total) = freed("a|b|c");
        assert_eq!(named.len(), total);
        // alt2 first: its branch (alt1: its branch `a`, then alt1, `b`; stop at end2), alt2, `c`, end2, end1, end.
        let kinds: Vec<u8> = named.iter().map(|n| n.0).collect();
        assert_eq!(kinds, [node::LITERAL, node::ALTERNATION, node::LITERAL, node::ALTERNATION, node::LITERAL, node::BRANCH_END, node::BRANCH_END, node::END]);
        let (named, total) = freed("(x|y)z|w");
        // The group's end node and `z` after it: only alt2's branch reaches them, past end1.
        assert_eq!(total - named.len(), 2);
        assert!(!named.contains(&(node::LITERAL, b"z".to_vec())), "z is leaked");
        // Nothing parsed, nothing freed; a chain a failed parse freed would be freed again.
        assert_eq!(Expression::new(1).destroy(), Ok(Vec::new()));
        let mut e = Expression::new(1);
        assert_eq!(e.parse(b"a"), 0);
        assert_eq!(e.parse(b"("), error::UNCLOSED_GROUP);
        assert_eq!(e.destroy(), Err(()));
    }

    /// and TestListenExpression: one expression per number, the first match wins.
    #[test]
    fn the_listen_list() {
        let mut list = Vec::new();
        assert_eq!(set_pattern(&mut list, b"GEN_I_WAS_ATTACKED", 1), 0);
        assert_eq!(set_pattern(&mut list, b"**", 20), 0);
        assert_eq!(set_pattern(&mut list, b"GEN_COMBAT_ACTIVE", 15), 0);
        assert_eq!(test_listen(&list, b"GEN_COMBAT_ACTIVE"), Ok(Some((20, vec![b"GEN_COMBAT_ACTIVE".to_vec(), b"GEN_COMBAT_ACTIVE".to_vec()]))));
        assert_eq!(set_pattern(&mut list, b"never", 20), 0);
        assert_eq!(list.len(), 3);
        assert_eq!(test_listen(&list, b"GEN_COMBAT_ACTIVE").map(|m| m.map(|(n, _)| n)), Ok(Some(15)));
        assert_eq!(test_listen(&list, b"something else"), Ok(None));
    }
}
