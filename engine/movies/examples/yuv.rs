//! Writes the first N frames of a movie (0: all) as raw yuv420p, the visible pixels Y then U
//! then V per frame (the layout `ffmpeg -f rawvideo -pix_fmt yuv420p` writes), to OUT or to
//! stdout ("-"), to compare with other decoders.
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 3 {
        eprintln!("usage: yuv MOVIE.bik FRAMES OUT|-");
        std::process::exit(2);
    }
    let (input, frames, output) = (&args[0], args[1].parse::<usize>().unwrap(), &args[2]);
    let mut movie = tsl_movies::Movie::open(input.as_ref()).unwrap();
    let frames = if frames == 0 { movie.header.frames as usize } else { frames };
    let mut out: Box<dyn Write> = if output == "-" { Box::new(std::io::BufWriter::new(std::io::stdout().lock())) } else { Box::new(std::io::BufWriter::new(std::fs::File::create(output).unwrap())) };
    let start = std::time::Instant::now();
    for i in 0..frames {
        match movie.next_frame() {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => eprintln!("frame {i}: {e}"),
        }
        let f = movie.frame();
        for p in [f.y(), f.u(), f.v()] {
            for y in 0..p.height {
                out.write_all(p.row(y)).unwrap();
            }
        }
    }
    out.flush().unwrap();
    eprintln!("{input}: {:?} in {:.2} s", movie.video.stats, start.elapsed().as_secs_f64());
}
