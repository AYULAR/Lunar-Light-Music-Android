//! `try <folder> <command> <json>`: one command on the computer, without an account.
use std::path::Path;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let dir = Path::new(&a[1]);
    let l = lunar::Lunar::open(&dir.join("files"), &dir.join("cache")).unwrap();
    for c in a[2..].chunks(2) {
        let t = std::time::Instant::now();
        let v = l.call(&c[0], &serde_json::from_str(&c[1]).unwrap());
        eprintln!("{} {:?}", c[0], t.elapsed());
        println!("{v}");
    }
}
