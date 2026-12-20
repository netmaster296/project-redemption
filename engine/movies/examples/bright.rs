//! Finds the frame of each movie with the most pixels above studio white (Y > 235).
fn main() {
    for path in std::env::args().skip(1) {
        let mut m = tsl_movies::Movie::open(path.as_ref()).unwrap();
        let (mut best, mut at, mut i) = (0, 0, 0);
        while m.next_frame().unwrap() {
            let n = m.frame().y().packed().iter().filter(|&&y| y > 235).count();
            if n > best {
                best = n;
                at = i;
            }
            i += 1;
        }
        println!("{path}: frame {at}: {best} pixels above 235");
    }
}
