//! Prints each audio packet whose reported decoded size isn't what its blocks decode to.
fn main() {
    let path = std::env::args().nth(1).expect("MOVIE.bik");
    let movie = tsl_movies::Movie::open(path.as_ref()).unwrap();
    let mut dec = tsl_movies::AudioDecoder::new(&movie.header.audio[0]).unwrap();
    let mut out = Vec::new();
    let (mut packets, mut odd) = (0, 0);
    for i in 0..movie.header.frames as usize {
        let p = movie.packet(i).unwrap();
        let a = p.audio[0];
        if a.is_empty() {
            continue;
        }
        packets += 1;
        let before = out.len();
        dec.decode(a, &mut out).unwrap();
        let reported = u32::from_le_bytes([a[0], a[1], a[2], a[3]]) as usize;
        let decoded = (out.len() - before) * 2;
        if reported != decoded {
            odd += 1;
            if odd <= 10 {
                println!("frame {i}: packet {} bytes, reported {reported}, decoded {decoded} ({} blocks)", a.len(), decoded / (dec.block_samples() * dec.channels * 2));
            }
        }
    }
    println!("{packets} packets, {odd} differ");
}
