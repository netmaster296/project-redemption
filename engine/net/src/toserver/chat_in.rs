use super::{Ask, AskExt, Call, MessageReader, Res, Server};

/// The minors the handler sends.
pub const SENT: [u8; 6] = [1, 2, 3, 4, 6, 0xe];

pub fn handle(s: &mut impl Server, player: u32, minor: u8, m: &mut MessageReader) -> Res<u32> {
    if m.overflowed() {
        return Ok(0);
    }
    let mut name = Vec::new();
    let target = if minor == 4 {
        if m.boolean() == 0 {
            m.dword()
        } else {
            name = m.exo_string();
            s.act(Call::ResolvePlayer { name: name.clone() })?
        }
    } else {
        u32::MAX
    };
    let text = m.exo_string();
    if m.overflowed() || m.left() {
        return Ok(0);
    }
    let Some(from) = s.object(Ask::PlayerObject(player))? else { return Ok(0) };
    if !SENT.contains(&minor) {
        return Ok(0);
    }
    s.act(Call::ChatMessage { kind: minor, from, text, target, name })
}

/// Major 0xb: answers 1 and reads nothing.
pub fn other(_s: &mut impl Server, _player: u32, _minor: u8, _m: &mut MessageReader) -> Res<u32> {
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::super::fake::{Fake, PC};
    use super::super::{Ask, handle as dispatch};
    use super::*;

    fn frame(major: u8, minor: u8, body: &[u8]) -> Vec<u8> {
        let mut f = vec![b'p', major, minor];
        f.extend_from_slice(body);
        f
    }

    fn string(out: &mut Vec<u8>, s: &str) {
        out.extend_from_slice(&(s.len() as u32).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }

    #[test]
    fn a_talk_message_is_sent_for_the_players_object() {
        let mut body = Vec::new();
        string(&mut body, "hello");
        let mut w = Fake::permissive();
        let h = dispatch(&mut w, 1, &frame(9, 1, &body)).unwrap();
        assert_eq!((h.ret, h.read), (Some(1), 9));
        assert_eq!(w.calls, vec![Call::ChatMessage { kind: 1, from: PC, text: b"hello".to_vec(), target: u32::MAX, name: vec![] }]);
    }

    #[test]
    fn a_whisper_to_an_id_or_to_a_name() {
        let mut body = 0u32.to_le_bytes().to_vec();
        body.extend_from_slice(&7u32.to_le_bytes());
        string(&mut body, "psst");
        let mut w = Fake::permissive();
        assert_eq!(dispatch(&mut w, 1, &frame(9, 4, &body)).unwrap().ret, Some(1));
        assert_eq!(w.calls, vec![Call::ChatMessage { kind: 4, from: PC, text: b"psst".to_vec(), target: 7, name: vec![] }]);
        let mut body = 1u32.to_le_bytes().to_vec();
        string(&mut body, "Atton");
        string(&mut body, "psst");
        let mut w = Fake::permissive().returning("ResolvePlayer", 3);
        assert_eq!(dispatch(&mut w, 1, &frame(9, 4, &body)).unwrap().ret, Some(1));
        assert_eq!(
            w.calls,
            vec![
                Call::ResolvePlayer { name: b"Atton".to_vec() },
                Call::ChatMessage { kind: 4, from: PC, text: b"psst".to_vec(), target: 3, name: b"Atton".to_vec() },
            ]
        );
    }

    #[test]
    fn only_six_minors_are_sent_and_a_player_needs_an_object() {
        let mut body = Vec::new();
        string(&mut body, "x");
        for minor in 0..=0x10u8 {
            let mut w = Fake::permissive();
            let ret = dispatch(&mut w, 1, &frame(9, minor, &if minor == 4 { [vec![0, 0, 0, 0, 1, 0, 0, 0], body.clone()].concat() } else { body.clone() }))
                .unwrap()
                .ret;
            assert_eq!(w.calls.len(), usize::from(SENT.contains(&minor)), "minor {minor}");
            assert_eq!(ret, Some(u32::from(SENT.contains(&minor))), "minor {minor}");
        }
        // No object: 0 and nothing sent.
        let mut w = Fake::permissive().with(Ask::PlayerObject(1), u32::MAX);
        assert_eq!(dispatch(&mut w, 1, &frame(9, 1, &body)).unwrap().ret, Some(0));
        assert!(w.calls.is_empty());
        // An unreadable or longer body: 0.
        let mut w = Fake::permissive();
        assert_eq!(dispatch(&mut w, 1, &frame(9, 1, &[9, 0, 0, 0, 1])).unwrap().ret, Some(0));
        let mut long = body.clone();
        long.push(0);
        assert_eq!(dispatch(&mut w, 1, &frame(9, 1, &long)).unwrap().ret, Some(0));
        assert!(w.calls.is_empty());
    }

    #[test]
    fn the_other_chat_major_answers_one_and_reads_nothing() {
        let mut w = Fake::permissive();
        let h = dispatch(&mut w, 1, &frame(0xb, 1, &[1, 2, 3])).unwrap();
        assert_eq!((h.ret, h.read), (Some(1), 0));
        assert!(w.calls.is_empty());
    }
}
