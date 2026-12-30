//! Scan-to-email (D-256): whoever knows an address writes the email, so
//! reading it never fails, each file it names can be taken out as it was
//! measured, and nothing is proven that the mail service did not say.
#![no_main]

use app::scan_mail::message;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|raw: &[u8]| {
    let Some(read) = message::read(raw, "in.recordant.test", "amazonses.com") else {
        return;
    };
    for (number, file) in read.files.iter().enumerate().take(message::MOST_FILES) {
        assert_eq!(message::file(raw, number).map(|it| it.len()), Some(file.size));
        assert!(!file.name.is_empty() && file.name.chars().count() <= 255);
        assert!(!file.name.chars().any(char::is_control));
        assert!(file.media_type.is_ascii() && file.media_type.len() <= 127);
    }
    assert_eq!(message::file(raw, read.files.len()), None);
    for name in &read.to {
        assert!(!name.is_empty() && !name.contains(['@', ' ']));
    }
    if read.proven {
        assert!(read.from.is_some());
        let said = String::from_utf8_lossy(raw).to_lowercase();
        assert!(said.contains("authentication-results") && said.contains("pass"));
    }
});
