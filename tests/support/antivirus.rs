//! Whether the virus scanner runs here (W3.4): `scripts/clamav.sh start`. A
//! test that needs it asks [`scanner_ready`] first.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Mutex, OnceLock};

/// Whether the scanner answers. Where it must (`REQUIRE_ANTIVIRUS=1`, as in
/// CI), a missing one fails the test instead of passing it over.
pub fn scanner_ready() -> bool {
    let ready = UnixStream::connect("/tmp/recordant-clamav/socket/clamd.sock").is_ok();
    if !ready {
        assert!(
            std::env::var_os("REQUIRE_ANTIVIRUS").is_none(),
            "REQUIRE_ANTIVIRUS is set, but no virus scanner answers: scripts/clamav.sh start"
        );
        eprintln!("Skipped: no virus scanner answers (scripts/clamav.sh start).");
    }
    ready
}

/// What the stand-in calls a virus: EICAR's own name in its test file. In
/// pieces, or a scanner would take this file for one.
pub fn test_virus() -> Vec<u8> {
    [
        r"X5O!P%@AP[4\PZX54(P^)7CC)7}$",
        "EICAR-STANDARD-",
        "ANTIVIRUS-TEST-FILE!$H+H*",
    ]
    .concat()
    .into_bytes()
}

/// What the stand-in cannot look into.
pub const TOO_DEEP: &[u8] = b"PACKED-TOO-DEEPLY";

/// What it fails over: it hangs up without a word.
pub const TOO_MUCH: &[u8] = b"THE-SCANNER-FAILS";

/// Viruses that became known since, by what is in them: tests run beside each
/// other, so each has its own.
static KNOWN_SINCE: Mutex<Vec<(Vec<u8>, String)>> = Mutex::new(Vec::new());

/// From now on every stand-in calls a file that holds `content` by the name
/// of the virus `name` (W16.8).
pub fn learn(content: &[u8], name: &str) {
    forget(content);
    let mut known = KNOWN_SINCE.lock().expect("nobody panicked with it");
    known.push((content.to_vec(), name.to_owned()));
}

/// It was wrong about `content`: that is clean again.
pub fn forget(content: &[u8]) {
    let mut known = KNOWN_SINCE.lock().expect("nobody panicked with it");
    known.retain(|(virus, _)| virus != content);
}

/// Newer than any day a test travels to.
const NEVER_OLD: &str = "Fri Jan 01 00:00:00 2100";

/// A stand-in for the scanner (W3.3), for tests about what we do with its
/// answers: it finds [`test_virus`], gives up on [`TOO_DEEP`] and fails over [`TOO_MUCH`]. The real
/// one has its own tests (`tests/antivirus.rs`).
pub fn stand_in() -> &'static str {
    static SOCKET: OnceLock<String> = OnceLock::new();
    SOCKET.get_or_init(|| stand_in_with(NEVER_OLD))
}

/// The same with signatures made on `made`, as ClamAV writes a day.
pub fn stand_in_with(made: &'static str) -> String {
    let folder = tempfile::tempdir().expect("a folder").keep();
    let socket = folder.join("clamd.sock");
    let listener = UnixListener::bind(&socket).expect("a socket");
    std::thread::spawn(move || {
        for asker in listener.incoming().flatten() {
            // An asker that goes away is no reason to stop.
            std::thread::spawn(move || drop(answer(asker, made)));
        }
    });
    socket.to_str().expect("a plain path").to_owned()
}

fn answer(mut asker: UnixStream, made: &str) -> std::io::Result<()> {
    let mut question = Vec::new();
    while question.last() != Some(&0) {
        let mut byte = [0];
        asker.read_exact(&mut byte)?;
        question.push(byte[0]);
    }
    if question == b"zVERSION\0" {
        return asker.write_all(format!("ClamAV 1.5.5/28210/{made}\0").as_bytes());
    }
    let mut file = Vec::new();
    loop {
        let mut length = [0; 4];
        asker.read_exact(&mut length)?;
        let length = u32::from_be_bytes(length) as usize;
        if length == 0 {
            break;
        }
        let start = file.len();
        file.resize(start + length, 0);
        asker.read_exact(&mut file[start..])?;
    }
    let has = |what: &[u8]| file.windows(what.len()).any(|part| part == what);
    if has(TOO_MUCH) {
        return Ok(());
    }
    let known = KNOWN_SINCE.lock().expect("nobody panicked with it").clone();
    if let Some((_, name)) = known.iter().find(|(virus, _)| has(virus)) {
        return asker.write_all(format!("stream: {name} FOUND\0").as_bytes());
    }
    asker.write_all(if has(&test_virus()) {
        b"stream: Eicar-Test-Signature FOUND\0"
    } else if has(TOO_DEEP) {
        b"stream: Heuristics.Limits.Exceeded.MaxRecursion FOUND\0"
    } else {
        b"stream: OK\0"
    })
}
