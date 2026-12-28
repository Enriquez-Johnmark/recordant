//! The answer of a time-stamp authority (D-226): any bytes are an answer to
//! what was asked, another one or none, and nothing else happens.
#![no_main]

use app::stamps::answers;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|answer: &[u8]| {
    // What `openssl ts` was asked for the seed.
    let hash = [7; 32];
    let number = [0x41, 2, 3, 4, 5, 6, 7, 8];
    if answers(answer, &hash, &number) == Ok(true) {
        let has = |part: &[u8]| answer.windows(part.len()).any(|bytes| bytes == part);
        assert!(has(&hash) && has(&number));
    }
});
