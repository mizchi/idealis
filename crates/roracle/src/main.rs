use std::io::{self, BufRead, Write};

fn main() {
    let diagnose = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [flag] if flag == "--diagnose" => true,
        _ => {
            eprintln!("usage: roracle [--diagnose] < requests.jsonl");
            std::process::exit(2);
        }
    };
    let mut output = io::BufWriter::new(io::stdout().lock());
    for input in io::stdin().lock().lines() {
        let input = input.expect("read oracle request");
        let response = if diagnose {
            let (response, diagnostics) = roracle::dispatch_json_diagnosed(input.as_bytes());
            for diagnostic in diagnostics {
                eprintln!("{diagnostic}");
            }
            response
        } else {
            roracle::dispatch_json(input.as_bytes())
        };
        output.write_all(&response).expect("write oracle response");
        output.write_all(b"\n").expect("write newline");
        output.flush().expect("flush oracle response");
    }
}
