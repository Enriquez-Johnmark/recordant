//! What an email says that matters here (W10.4, D-256): to which address it
//! went, whom it is from and whether that is so, and its files. Everything in
//! it is untrusted, and nothing of its text is kept.
//!
//! Whether it is from whom it says is what the mail service found, in the
//! `Authentication-Results` it adds: DMARC, or, for a domain that has none,
//! SPF or DKIM of that very domain. Anything unclear is not proven, so an
//! admin looks at it.

use mail_parser::{MessageParser, MessagePart};

/// The most files one message brings.
pub const MOST_FILES: usize = 50;
/// How many of our addresses are looked at in one message: whoever writes to
/// more is not a copier.
const MOST_ADDRESSES: usize = 50;

/// An email, as far as it matters here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// What stands before the `@` of each address of ours it went to.
    pub to: Vec<String>,
    /// The one address it says it is from; none when that is not clear.
    pub from: Option<String>,
    /// Whether it is from there.
    pub proven: bool,
    pub files: Vec<File>,
}

/// A file in it, by its place in [`Message::files`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub name: String,
    /// What the sender says it is; the checks find out.
    pub media_type: String,
    pub size: usize,
}

/// Read `raw`, a message to an address at `domain` that `checked_by` took in.
#[must_use]
pub fn read(raw: &[u8], domain: &str, checked_by: &str) -> Option<Message> {
    let parsed = MessageParser::default().parse(raw)?;
    let from = from(&parsed);
    let proven = from
        .as_deref()
        .and_then(|from| from.rsplit_once('@'))
        .is_some_and(|(_, domain)| is_proven(&results(&parsed, checked_by), domain));
    Some(Message {
        to: ours(&parsed, domain),
        from,
        proven,
        files: files(&parsed)
            .enumerate()
            .map(|(number, part)| described(number, &part))
            .collect(),
    })
}

/// File `number` of `raw`; none when there is no such file.
#[must_use]
pub fn file(raw: &[u8], number: usize) -> Option<Vec<u8>> {
    let parsed = MessageParser::default().parse(raw)?;
    let part = files(&parsed).nth(number)?;
    Some(contents(&part))
}

/// An address as it is compared and kept.
pub(super) fn tidy(address: &str) -> Option<String> {
    let address = address.trim().to_lowercase();
    let (name, domain) = address.split_once('@')?;
    let whole = !name.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && address.len() <= 254
        && !address.contains(|c: char| c.is_whitespace() || c.is_control());
    whole.then_some(address)
}

/// Whom it says it is from: one address in one line, or it is not clear.
fn from(parsed: &mail_parser::Message<'_>) -> Option<String> {
    let mut lines = parsed.all_from();
    let line = lines.next()?;
    let mut names = line.mailboxes();
    let one = tidy(names.next()?.address()?)?;
    (names.next().is_none() && lines.next().is_none()).then_some(one)
}

/// Our addresses it went to. A copy to someone unseen is not in the first two
/// lines, and then in the line of the server that took it in, the first of
/// its kind.
fn ours(parsed: &mail_parser::Message<'_>, domain: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut add = |address: &str| {
        let Some(address) = tidy(address) else {
            return;
        };
        if let Some((name, at)) = address.split_once('@')
            && at.eq_ignore_ascii_case(domain)
            && found.len() < MOST_ADDRESSES
            && !found.iter().any(|there| there == name)
        {
            found.push(name.to_owned());
        }
    };
    for list in parsed.all_to().chain(parsed.all_cc()) {
        for address in list.mailboxes().filter_map(|one| one.address()) {
            add(address);
        }
    }
    let taken_in = parsed
        .headers()
        .iter()
        .find(|line| line.raw_name().eq_ignore_ascii_case("received"));
    if let Some(line) = taken_in {
        let said = String::from_utf8_lossy(line.raw_value());
        for word in said.split(|c: char| c.is_whitespace() || "<>;()".contains(c)) {
            add(word);
        }
    }
    found
}

/// What `checked_by` found, piece by piece: the first `Authentication-Results`
/// of the message, which it puts on top. Nothing when that is another's, when
/// a second one claims to be its own, or when it has a quoted piece, in which
/// a sender could write a result of their own.
fn results(parsed: &mail_parser::Message<'_>, checked_by: &str) -> Vec<Vec<String>> {
    let mut own = parsed
        .headers()
        .iter()
        .filter(|line| {
            line.raw_name()
                .eq_ignore_ascii_case("authentication-results")
        })
        .map(|line| without_comments(&String::from_utf8_lossy(line.raw_value())));
    let by = |said: &str| {
        said.split(';')
            .next()
            .and_then(|first| first.split_whitespace().next())
            .is_some_and(|by| by.eq_ignore_ascii_case(checked_by))
    };
    let Some(first) = own.next() else {
        return Vec::new();
    };
    if !by(&first) || first.contains(['"', '\\']) || own.any(|other| by(&other)) {
        return Vec::new();
    }
    first
        .split(';')
        .skip(1)
        .map(|piece| {
            piece
                .split_whitespace()
                .map(str::to_ascii_lowercase)
                .collect()
        })
        .collect()
}

/// A line without what stands in brackets, which is for people to read.
fn without_comments(line: &str) -> String {
    let mut depth = 0_u32;
    let mut kept = String::with_capacity(line.len());
    for letter in line.chars() {
        match letter {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth > 0 && !matches!(letter, '"' | '\\') => {}
            _ => kept.push(letter),
        }
    }
    kept
}

/// Whether what was found proves that a message is from `domain`.
fn is_proven(results: &[Vec<String>], domain: &str) -> bool {
    let of = |method: &str| {
        let method = format!("{method}=");
        results.iter().filter_map(move |piece| {
            let (first, rest) = piece.split_first()?;
            Some((first.strip_prefix(&method)?.to_owned(), rest))
        })
    };
    // The domain that `rest` names under one of `names`, alone or after an @.
    let same = |rest: &[String], names: &[&str]| {
        rest.iter().any(|word| {
            word.split_once('=').is_some_and(|(name, value)| {
                let at = value.rsplit_once('@').map_or(value, |(_, at)| at);
                names.contains(&name) && at.eq_ignore_ascii_case(domain)
            })
        })
    };
    let mut dmarc = of("dmarc");
    match (dmarc.next(), dmarc.next()) {
        (_, Some(_)) => false,
        (Some((found, rest)), None) if found != "none" => {
            found == "pass" && same(rest, &["header.from"])
        }
        _ => {
            of("spf").any(|(found, rest)| {
                found == "pass" && same(rest, &["envelope-from", "smtp.mailfrom"])
            }) || of("dkim")
                .any(|(found, rest)| found == "pass" && same(rest, &["header.i", "header.d"]))
        }
    }
}

/// The files of a message, in its order. The picture under someone's name is
/// a part of the text, and a message sent on inside another is one file.
fn files<'m>(parsed: &'m mail_parser::Message<'_>) -> impl Iterator<Item = MessagePart<'m>> {
    let root = parsed.root();
    let mut parts: Vec<MessagePart<'m>> = root.attachments().collect();
    // A scanner may send its scan to be shown in the text.
    parts.extend(
        root.text_body()
            .chain(root.html_body())
            .filter(|shown| shown.attachment_name().is_some()),
    );
    parts.sort_by_key(MessagePart::offset_body);
    parts.dedup_by_key(|part| part.offset_body());
    parts.into_iter().filter(|part| {
        let picture = part
            .content_type()
            .is_some_and(|kind| kind.ctype().eq_ignore_ascii_case("image"));
        let attached = part
            .content_disposition()
            .is_some_and(|how| how.is_attachment());
        !(picture && part.content_id().is_some() && !attached)
    })
}

/// A nested message as it is written, anything else as it was before it was
/// packed for the way.
fn contents(part: &MessagePart<'_>) -> Vec<u8> {
    part.decoded().into_owned()
}

fn described(number: usize, part: &MessagePart<'_>) -> File {
    let media_type = part
        .content_type()
        .and_then(|kind| Some(format!("{}/{}", kind.ctype(), kind.subtype()?)))
        .map(|kind| kind.to_ascii_lowercase())
        .filter(|kind| {
            kind.len() <= 127
                && kind
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/.+-_".contains(&b))
        })
        .unwrap_or_else(|| "application/octet-stream".to_owned());
    let name: String = part
        .attachment_name()
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let name: String = name.trim().chars().take(255).collect();
    let name = name.trim_end().to_owned();
    File {
        name: if name.is_empty() {
            let ending = match media_type.as_str() {
                "application/pdf" => ".pdf",
                "image/jpeg" => ".jpg",
                "image/png" => ".png",
                "image/tiff" => ".tif",
                "message/rfc822" => ".eml",
                _ => "",
            };
            format!("Scan {}{ending}", number + 1)
        } else {
            name
        },
        media_type,
        size: contents(part).len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOMAIN: &str = "in.recordant.test";
    const BY: &str = "amazonses.com";

    /// A message with `lines` on top and one PDF file in it.
    fn message(lines: &str) -> String {
        format!(
            "{lines}\r\nSubject: Scan\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
             --b\r\nContent-Type: text/plain\r\n\r\nSent from the copier.\r\n\
             --b\r\nContent-Type: application/pdf; name=\"scan.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\
             Content-Disposition: attachment; filename=\"scan.pdf\"\r\n\r\nJVBERi0xLjQ=\r\n--b--\r\n"
        )
    }

    fn proven(results: &str) -> bool {
        let raw = message(&format!(
            "{results}\r\nFrom: Copier <copier@reyes.ph>\r\nTo: scan-abc@in.recordant.test"
        ));
        read(raw.as_bytes(), DOMAIN, BY).is_some_and(|message| message.proven)
    }

    #[laravel::test]
    fn a_message_says_where_it_went_and_what_it_brings() {
        let raw = message(
            "From: Copier <Copier@Reyes.PH>\r\nTo: \"Inbox\" <SCAN-abc@IN.recordant.test>, ana@reyes.ph\r\n\
             Cc: scan-abc@in.recordant.test, scan-def@in.recordant.test",
        );
        let read = read(raw.as_bytes(), DOMAIN, BY).expect("a message");
        assert_eq!(read.to, ["scan-abc", "scan-def"]);
        assert_eq!(read.from.as_deref(), Some("copier@reyes.ph"));
        assert!(!read.proven);
        let scan = File {
            name: "scan.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            size: 8,
        };
        assert_eq!(read.files, [scan]);
        assert_eq!(file(raw.as_bytes(), 0).as_deref(), Some(&b"%PDF-1.4"[..]));
        assert_eq!(file(raw.as_bytes(), 1), None);
    }

    #[laravel::test]
    fn a_copy_to_someone_unseen_is_found_where_it_was_taken_in() {
        let raw = message(
            "Received: from mail.reyes.ph by inbound-smtp.test with SMTP id x\r\n for scan-abc@in.recordant.test;\r\n Wed, 30 Dec 2026 04:00:00 +0000\r\n\
             Received: from copier for scan-old@in.recordant.test; Wed, 30 Dec 2026 03:59:59 +0000\r\n\
             From: copier@reyes.ph\r\nTo: ana@reyes.ph",
        );
        let read = read(raw.as_bytes(), DOMAIN, BY).expect("a message");
        assert_eq!(read.to, ["scan-abc"]);
    }

    #[laravel::test]
    fn an_address_is_compared_in_one_way_or_is_none() {
        assert_eq!(tidy(" Ana@Reyes.PH ").as_deref(), Some("ana@reyes.ph"));
        for none in [
            "ana",
            "@reyes.ph",
            "ana@",
            "ana@reyes@ph",
            "a na@reyes.ph",
            "a\u{1}na@reyes.ph",
        ] {
            assert_eq!(tidy(none), None, "{none:?}");
        }
        let long = |many: usize| format!("{}@reyes.ph", "a".repeat(many - 9));
        assert!(tidy(&long(254)).is_some() && tidy(&long(255)).is_none());
    }

    #[laravel::test]
    fn only_so_many_addresses_are_looked_at() {
        let to: Vec<_> = (0..60)
            .map(|number| format!("scan-{number}@{DOMAIN}"))
            .collect();
        let raw = message(&format!("From: a@reyes.ph\r\nTo: {}", to.join(",\r\n ")));
        let read = read(raw.as_bytes(), DOMAIN, BY).expect("a message");
        assert_eq!(read.to.len(), 50);
        assert_eq!(read.to.last().map(String::as_str), Some("scan-49"));
    }

    #[laravel::test]
    fn a_sender_is_proven_by_dmarc_or_by_a_check_of_the_same_domain() {
        for (results, expected) in [
            (
                "amazonses.com; spf=pass (spfCheck: x) client-ip=10.0.0.1; envelope-from=copier@reyes.ph; helo=a; dkim=pass header.i=reyes.ph; dmarc=pass header.from=copier@reyes.ph;",
                true,
            ),
            ("amazonses.com; dmarc=pass header.from=reyes.ph", true),
            // Of another domain, or not passed.
            ("amazonses.com; dmarc=pass header.from=other.ph", false),
            (
                "amazonses.com; spf=pass smtp.mailfrom=reyes.ph; dmarc=fail header.from=reyes.ph",
                false,
            ),
            (
                "amazonses.com; spf=pass smtp.mailfrom=reyes.ph; dmarc=temperror header.from=reyes.ph",
                false,
            ),
            // A domain without DMARC.
            (
                "amazonses.com; spf=pass envelope-from=bounce@reyes.ph; dmarc=none header.from=reyes.ph",
                true,
            ),
            (
                "amazonses.com; spf=fail smtp.mailfrom=reyes.ph; dkim=pass header.d=reyes.ph",
                true,
            ),
            (
                "amazonses.com; spf=pass smtp.mailfrom=other.ph; dkim=pass header.i=@mail.reyes.ph",
                false,
            ),
            (
                "amazonses.com; spf=softfail smtp.mailfrom=reyes.ph; dkim=permerror header.i=reyes.ph",
                false,
            ),
            // Two findings of one kind say nothing, whatever else passed.
            (
                "amazonses.com; spf=pass smtp.mailfrom=reyes.ph; dmarc=none; dmarc=fail header.from=reyes.ph",
                false,
            ),
            // What stands in brackets was found by nobody, and one that was
            // never opened closes nothing.
            (
                "amazonses.com; spf=pass ( envelope-from=reyes.ph ) envelope-from=a@other.ph",
                false,
            ),
            ("amazonses.com; spf=pass ) envelope-from=a@reyes.ph", true),
            ("amazonses.com; none", false),
            ("amazonses.com", false),
            // Someone else's word, or a sender's own.
            ("example.com; dmarc=pass header.from=reyes.ph", false),
            (
                "amazonses.com; dmarc=none; dmarc=pass header.from=reyes.ph",
                false,
            ),
            (
                "amazonses.com; spf=pass envelope-from=\"x; dkim=pass header.i=reyes.ph \"@other.ph",
                false,
            ),
            (
                "amazonses.com; spf=pass (of \"x) ; dkim=pass header.i=reyes.ph (\"@other.ph) envelope-from=a@other.ph",
                false,
            ),
            (
                "amazonses.com; spf=pass (it says dkim=pass header.i=reyes.ph; dkim=pass header.i=reyes.ph) envelope-from=a@other.ph",
                false,
            ),
        ] {
            assert_eq!(
                proven(&format!("Authentication-Results: {results}")),
                expected,
                "{results}"
            );
        }
        assert!(!proven("X-Any: 1"));
        // The one on top counts, and nobody else's may call itself the same.
        let good = "Authentication-Results: amazonses.com; dmarc=pass header.from=reyes.ph";
        let theirs = "Authentication-Results: mx.other.ph; dmarc=fail header.from=reyes.ph";
        assert!(proven(&format!("{good}\r\n{theirs}")));
        assert!(!proven(&format!("{theirs}\r\n{good}")));
        assert!(!proven(&format!("{good}\r\n{good}")));
    }

    #[laravel::test]
    fn whom_it_is_from_is_one_address_or_not_known() {
        let good = "Authentication-Results: amazonses.com; dmarc=pass header.from=reyes.ph";
        for from in [
            "From: copier@reyes.ph, ana@reyes.ph",
            "From: copier@reyes.ph\r\nFrom: ana@reyes.ph",
            "From: copier",
            "From: @reyes.ph",
            "X-None: 1",
        ] {
            let raw = message(&format!("{good}\r\n{from}\r\nTo: scan-abc@{DOMAIN}"));
            let read = read(raw.as_bytes(), DOMAIN, BY).expect("a message");
            assert_eq!((read.from, read.proven), (None, false), "{from}");
        }
    }

    /// The names and sizes of the files of a message with `parts`.
    fn found(parts: &[&str]) -> Vec<(String, String, usize)> {
        let mut raw =
            "From: a@reyes.ph\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n".to_owned();
        for part in parts {
            raw.push_str("--b\r\n");
            raw.push_str(part);
            raw.push_str("\r\n");
        }
        raw.push_str("--b--\r\n");
        let read = read(raw.as_bytes(), DOMAIN, BY).expect("a message");
        for (number, there) in read.files.iter().enumerate() {
            let taken = file(raw.as_bytes(), number).expect("the file");
            assert_eq!(taken.len(), there.size, "{}", there.name);
        }
        read.files
            .into_iter()
            .map(|file| (file.name, file.media_type, file.size))
            .collect()
    }

    fn one(name: &str, media_type: &str, size: usize) -> (String, String, usize) {
        (name.to_owned(), media_type.to_owned(), size)
    }

    #[laravel::test]
    fn the_text_and_the_picture_under_a_name_are_no_files() {
        let text = "Content-Type: text/plain\r\n\r\nHere it is.";
        let logo = "Content-Type: image/png; name=\"logo.png\"\r\nContent-ID: <logo>\r\nContent-Disposition: inline; filename=\"logo.png\"\r\n\r\nabc";
        assert_eq!(found(&[text, logo]), []);
        let sent = logo.replace("inline", "attachment");
        assert_eq!(found(&[text, &sent]), [one("logo.png", "image/png", 3)]);
        let shown = "Content-Type: image/jpeg; name=\"scan.jpg\"\r\nContent-Disposition: inline\r\n\r\nabcd";
        assert_eq!(found(&[text, shown]), [one("scan.jpg", "image/jpeg", 4)]);
    }

    #[laravel::test]
    fn a_file_without_a_good_name_gets_one() {
        let file = |kind: &str, name: &str| {
            format!("Content-Type: {kind}\r\nContent-Disposition: attachment{name}\r\n\r\nabc")
        };
        for (kind, ending) in [
            ("application/pdf", ".pdf"),
            ("image/jpeg", ".jpg"),
            ("image/png", ".png"),
            ("image/tiff", ".tif"),
            ("application/zip", ""),
        ] {
            assert_eq!(
                found(&[&file(kind, "")]),
                [one(&format!("Scan 1{ending}"), kind, 3)]
            );
        }
        assert_eq!(
            found(&[&file("Application/PDF", "; filename=\" a\tb.pdf \"")]),
            [one("a b.pdf", "application/pdf", 3)]
        );
        let long = "x".repeat(300);
        let named = found(&[&file("application/pdf", &format!("; filename=\"{long}\""))]);
        assert_eq!(named[0].0.len(), 255);
        let kind = format!("application/{}", "x".repeat(200));
        assert_eq!(
            found(&[&file(&kind, "")]),
            [one("Scan 1", "application/octet-stream", 3)]
        );
        // Without a word on what it is.
        assert_eq!(
            found(&[
                "Content-Type: strange\r\nContent-Disposition: attachment; filename=\"a\"\r\n\r\nabc"
            ]),
            [one("a", "application/octet-stream", 3)]
        );
    }

    #[laravel::test]
    fn a_message_inside_another_is_one_file() {
        let inner = "Content-Type: message/rfc822\r\n\r\nFrom: b@reyes.ph\r\nContent-Type: multipart/mixed; boundary=\"c\"\r\n\r\n--c\r\nContent-Type: application/pdf; name=\"in.pdf\"\r\nContent-Disposition: attachment\r\n\r\nabc\r\n--c--";
        let found = found(&[inner]);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].0.as_str(), found[0].1.as_str()),
            ("Scan 1.eml", "message/rfc822")
        );
        assert!(found[0].2 > 100);
    }

    #[laravel::test]
    fn a_message_that_is_one_file_brings_it() {
        let raw =
            "From: a@reyes.ph\r\nContent-Type: application/pdf; name=\"only.pdf\"\r\n\r\n%PDF";
        let read = read(raw.as_bytes(), DOMAIN, BY).expect("a message");
        assert_eq!(read.files.len(), 1);
        assert_eq!(
            (read.files[0].name.as_str(), read.files[0].size),
            ("only.pdf", 4)
        );
    }
}
