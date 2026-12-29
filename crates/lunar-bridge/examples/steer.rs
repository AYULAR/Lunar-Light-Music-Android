//! The phone's side of steering a computer, from a terminal: a command and its JSON on each line.
//! `cargo run --example steer -- <folder>`; `keys` in place of the folder prints a key and its id.
use std::io::BufRead;

fn main() {
    let dir = std::env::args().nth(1).expect("a folder");
    if dir == "keys" {
        let key = lunar_link::new_key();
        return println!("{}\n{}", serde_json::json!(key), lunar_link::id_of(&key));
    }
    let dir = std::path::PathBuf::from(dir);
    let lunar = lunar::Lunar::open(&dir, &dir.join("cache")).expect("opens");
    let ears = lunar.clone();
    let t0 = std::time::Instant::now();
    std::thread::spawn(move || loop {
        let e = ears.call("pc_next", &serde_json::json!({}));
        if e["ev"] != "" {
            let text = e.to_string();
            println!("{:.2} {}", t0.elapsed().as_secs_f64(), text.chars().take(700).collect::<String>());
        }
    });
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let (cmd, args) = line.split_once(' ').unwrap_or((&line, "{}"));
        if cmd == "wait" {
            std::thread::sleep(std::time::Duration::from_secs_f64(args.parse().unwrap_or(1.)));
            continue;
        }
        let a = lunar.call(cmd, &serde_json::from_str(args).unwrap_or_default());
        println!("{:.2} > {cmd}: {}", t0.elapsed().as_secs_f64(), a.to_string().chars().take(300).collect::<String>());
    }
}
