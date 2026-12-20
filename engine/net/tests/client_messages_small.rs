use tsl_net::client::consume::NoView;
use tsl_net::client::{Consumed, consumed_with};
use tsl_net::loc::LocWire;
use tsl_net::write::Writer;

fn whole(frame: &[u8]) -> bool {
    matches!(consumed_with(frame, &NoView), Consumed::Bytes(n) if n as usize == frame.len() - 3)
}

#[test]
fn character_sheet_0x15_reads_an_object_for_minor_2() {
    let mut w = Writer::new();
    w.dword(0x8000_0012);
    assert!(whole(&w.finish(0x15, 2)));
    assert!(whole(&Writer::new().finish(0x15, 1)));
}

#[test]
fn character_download_0x2b() {
    let mut w = Writer::new();
    w.loc(&LocWire::Text(b"Name".to_vec()));
    w.loc(&LocWire::StrRef { gender: 0, strref: 42 });
    w.dword(5);
    w.bytes(&[1, 2, 3, 4, 5]);
    assert!(whole(&w.finish(0x2b, 2)));
    let mut w = Writer::new();
    w.exo_string(b"player");
    w.boolean(1);
    assert!(whole(&w.finish(0x2b, 3)));
}
