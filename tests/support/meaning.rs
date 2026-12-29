//! A stand-in for the model that says what texts mean (W14.18), for tests
//! about what we do with its answers: it knows a few things by several names,
//! in English and Filipino, and no more. The real one has its own tests
//! (`tests/meaning.rs`).

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

use app::meaning::Meaning;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

/// Words that mean the same are on one line.
const THINGS: [&[&str]; 4] = [
    &["rent", "renta", "upa", "space", "puwesto"],
    &["ends", "expire", "matatapos"],
    &["santos", "panaderya"],
    &["deposit", "bond"],
];

/// Start one: the path of its socket. Beside it, `heard` has every question
/// it got, a line each; it is the model named in `model`; and while there is
/// a file `wait`, no text is answered.
pub fn stand_in() -> String {
    let folder = tempfile::tempdir().expect("a folder").keep();
    std::fs::write(folder.join("model"), "first").expect("its name");
    std::fs::write(folder.join("heard"), "").expect("what it heard");
    let socket = folder.join("meaning.sock");
    let listener = UnixListener::bind(&socket).expect("a socket");
    std::thread::spawn(move || {
        for asker in listener.incoming().flatten() {
            let folder = folder.clone();
            // An asker that goes away is no reason to stop.
            std::thread::spawn(move || drop(answer(asker, &folder)));
        }
    });
    socket.to_str().expect("a plain path").to_owned()
}

/// The folder of the one the app of this test asks.
pub fn beside() -> PathBuf {
    let config = laravel::config();
    let socket = config
        .section::<Meaning>()
        .socket
        .as_ref()
        .expect("a stand-in");
    socket.parent().expect("its folder").to_owned()
}

/// What it was asked about so far.
pub fn heard() -> Vec<String> {
    let heard = std::fs::read_to_string(beside().join("heard")).expect("what it heard");
    heard.lines().map(str::to_owned).collect()
}

fn answer(mut asker: UnixStream, folder: &Path) -> std::io::Result<()> {
    let mut line = String::new();
    BufReader::new(asker.try_clone()?).read_line(&mut line)?;
    let question: Value = serde_json::from_str(&line)?;
    let texts: Vec<&str> = question["texts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut heard = std::fs::File::options()
        .append(true)
        .open(folder.join("heard"))?;
    for text in &texts {
        heard.write_all(format!("{text}\n").as_bytes())?;
    }
    while !texts.is_empty() && folder.join("wait").exists() {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let numbers: Vec<String> = texts
        .iter()
        .map(|text| STANDARD.encode(row(text)))
        .collect();
    let model = std::fs::read_to_string(folder.join("model"))?;
    asker.write_all(
        json!({ "model": model, "numbers": numbers })
            .to_string()
            .as_bytes(),
    )
}

/// 100 for each thing the text is about; the last says that it is about
/// something else.
fn row(text: &str) -> Vec<u8> {
    let text = text.to_lowercase();
    let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).collect();
    let mut row: Vec<u8> = THINGS
        .iter()
        .map(|names| 100 * u8::from(names.iter().any(|name| words.contains(name))))
        .collect();
    row.push(100 * u8::from(row.iter().all(|one| *one == 0)));
    row
}
