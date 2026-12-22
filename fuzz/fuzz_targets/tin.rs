//! A TIN (D-163): whatever is typed is refused, or is kept as 9 or 14
//! digits that read back as themselves when printed.
#![no_main]

use app::tin;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|typed: &str| {
    // What is printed is only ever a kept one, but it must never panic.
    let _printed = tin::formatted(typed);
    let Some(kept) = tin::digits(typed) else {
        return;
    };
    assert!(matches!(kept.len(), 9 | 14) && kept.bytes().all(|b| b.is_ascii_digit()));
    assert_eq!(tin::digits(&tin::formatted(&kept)), Some(kept));
});
