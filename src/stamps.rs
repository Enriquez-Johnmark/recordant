//! Time-stamps from an authority that is not us (W11.6, D-226; RFC 3161).
//!
//! A digest of an Activity log (`src/digests.rs`) says when it was made, but
//! only we say so. An authority signs that it had the digest's SHA-256 on a
//! date, so nobody can make a digest later and give it an earlier day, not
//! even we. It gets the SHA-256 alone: no company, no name and no entry.
//!
//! Its answer is kept as it came, because that is what
//! `openssl ts -verify -data <digest> -in <stamp> -CAfile <authority>` reads.
//! Here we look only at whether it answers what we asked. Its signature is
//! checked with that command, by whoever needs the proof: it takes the
//! authority's own certificate and not our word (docs/planning/ON-CALL.md).

use der::asn1::ObjectIdentifier;
use der::{Any, Decode, Encode, Tag, Tagged};
use laravel::config::Section;
use laravel::http::client;
use laravel::prelude::*;
use laravel::str;
use sha2::{Digest, Sha256};

/// The authority, on the web server.
#[derive(Clone, Section)]
pub struct Stamps {
    /// Where it takes requests, such as `https://freetsa.org/tsr`. Without
    /// it no digest gets a time-stamp.
    #[env("TIMESTAMP_URL")]
    pub url: Option<String>,
}

/// An authority's answer.
#[derive(Debug)]
pub struct Stamp(Vec<u8>);

impl Stamp {
    /// As it came, for a file.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// An answer is about 5 kB; anything much larger is no time-stamp.
const LARGEST: usize = 100_000;

const SHA256: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.16.840.1.101.3.4.2.1");

/// What stands before the hash in a request: version 1, and SHA-256.
const BEFORE_THE_HASH: [u8; 24] = [
    0x30, 0x43, 0x02, 0x01, 0x01, 0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65,
    0x03, 0x04, 0x02, 0x01, 0x05, 0x00, 0x04, 0x20,
];

/// A number that only this request has. The authority repeats it, so an
/// older answer to another request is no answer to this one.
fn number() -> [u8; 8] {
    let hash = Sha256::digest(str::random(32));
    let mut number = [0; 8];
    number.copy_from_slice(&hash[..8]);
    // Neither negative nor with a zero in front.
    number[0] = number[0] & 0x3f | 0x40;
    number
}

/// The request: the hash, the number, and that the authority's certificate
/// must come along, which a check years from now needs.
fn request(hash: &[u8], number: [u8; 8]) -> Vec<u8> {
    let after = [0x02, 0x08];
    [&BEFORE_THE_HASH, hash, &after, &number, &[0x01, 0x01, 0xff]].concat()
}

/// Ask the authority at `url` for a time-stamp on `file`.
///
/// # Errors
///
/// When it does not answer, after three tries, or gives something else.
pub async fn ask(url: &str, file: &[u8]) -> laravel::Result<Stamp> {
    let (hash, number) = (Sha256::digest(file), number());
    let answer = client::post(url)
        .body(request(&hash, number), "application/timestamp-query")
        .timeout(20.seconds())
        // Which also makes an answer other than 200 an error.
        .retry(3, 5.seconds())
        .await?
        .bytes()
        .to_vec();
    match answers(&answer, &hash, &number) {
        Ok(true) => Ok(Stamp(answer)),
        Ok(false) => Err(laravel::Error::msg(
            "the time-stamp authority answered something else than what was asked",
        )),
        Err(error) => Err(laravel::Error::msg(format!(
            "the time-stamp authority's answer cannot be read: {error}"
        ))),
    }
}

/// The parts of a sequence.
fn parts(of: &Any) -> der::Result<Vec<Any>> {
    Vec::from_der(&of.to_der()?)
}

/// The part at `n`, or an error when there are fewer.
fn part(of: &Any, n: usize) -> der::Result<Any> {
    let end = || der::Error::incomplete(der::Length::ZERO);
    parts(of)?.into_iter().nth(n).ok_or_else(end)
}

/// Whether `answer` is a time-stamp on `hash` with `number` in it.
///
/// # Errors
///
/// When it is no answer of an authority at all.
pub fn answers(answer: &[u8], hash: &[u8], number: &[u8]) -> der::Result<bool> {
    if answer.len() > LARGEST {
        return Ok(false);
    }
    let answer = Any::from_der(answer)?;
    // Granted, or granted with changes. A refusal has nothing after it.
    let status = part(&part(&answer, 0)?, 0)?;
    if !matches!(status.value(), [0 | 1]) {
        return Ok(false);
    }
    let signed = Any::from_der(part(&part(&answer, 1)?, 1)?.value())?;
    let content = Any::from_der(part(&part(&signed, 2)?, 1)?.value())?;
    let says = Any::from_der(content.value())?;

    let of_what = part(&says, 2)?;
    let method = part(&part(&of_what, 0)?, 0)?;
    let is_ours =
        method.decode_as::<ObjectIdentifier>()? == SHA256 && part(&of_what, 1)?.value() == hash;
    // After the time come how exact it is, whether they are in order, and
    // then the number.
    let repeated = parts(&says)?
        .iter()
        .skip(5)
        .any(|part| part.tag() == Tag::Integer && part.value() == number);
    Ok(is_ours && repeated)
}

#[cfg(test)]
mod tests {
    use der::asn1::ObjectIdentifier;
    use der::{Any, Decode, Encode, Tag};

    use super::{LARGEST, SHA256, answers, number, request};

    const HASH: [u8; 32] = [7; 32];
    const NUMBER: [u8; 8] = [0x41, 2, 3, 4, 5, 6, 7, 8];

    /// An answer with no more in it than we look at.
    fn answer(status: u8, method: ObjectIdentifier, hash: &[u8], after: &[&[u8]]) -> Vec<u8> {
        let tidy = |tag: Tag, parts: &[&[u8]]| {
            Any::new(tag, parts.concat())
                .and_then(|any| any.to_der())
                .expect("a piece")
        };
        let list = |parts: &[&[u8]]| tidy(Tag::Sequence, parts);
        let inside = |part: &[u8]| {
            let mut whole = tidy(Tag::OctetString, &[part]);
            whole[0] = 0xa0;
            whole
        };
        let oid = |id: ObjectIdentifier| id.to_der().expect("an id");
        let whole = |n: u8| tidy(Tag::Integer, &[&[n]]);
        let of_what = list(&[&list(&[&oid(method)]), &tidy(Tag::OctetString, &[hash])]);
        let time = tidy(Tag::GeneralizedTime, &[b"20261228040000.92Z"]);
        let says = list(&[
            &whole(1),
            &oid(SHA256),
            &of_what,
            &whole(9),
            &time,
            &after.concat(),
        ]);
        let content = list(&[&oid(SHA256), &inside(&tidy(Tag::OctetString, &[&says]))]);
        let signed = list(&[&whole(3), &tidy(Tag::Set, &[]), &content]);
        let token = list(&[&oid(SHA256), &inside(&signed)]);
        list(&[&list(&[&whole(status)]), &token])
    }

    fn repeating(number: &[u8]) -> Vec<u8> {
        [&[0x02, 0x08], number].concat()
    }

    /// Which answers are one to what was asked.
    #[test]
    fn only_an_answer_to_what_was_asked_will_do() {
        let sha1 = ObjectIdentifier::new_unwrap("1.3.14.3.2.26");
        let ours = repeating(&NUMBER);
        let says = |answer: Vec<u8>| answers(&answer, &HASH, &NUMBER).expect("it reads");
        for granted in [0, 1] {
            assert!(says(answer(granted, SHA256, &HASH, &[&ours])));
        }
        // How exact the time is may stand before the number.
        let exact = [0x30, 0x03, 0x02, 0x01, 0x01];
        assert!(says(answer(0, SHA256, &HASH, &[&exact, &ours])));

        assert!(!says(answer(2, SHA256, &HASH, &[&ours])), "refused");
        assert!(!says(answer(0, sha1, &HASH, &[&ours])), "another method");
        assert!(!says(answer(0, SHA256, &[8; 32], &[&ours])), "another file");
        assert!(!says(answer(0, SHA256, &HASH, &[])), "no number");
        let other = repeating(&[0x41; 8]);
        assert!(!says(answer(0, SHA256, &HASH, &[&other])), "an older one");
        assert!(!says(vec![0; LARGEST + 1]), "far too long");
        // A refusal may have nothing after its status.
        let refused = [0x30, 0x05, 0x30, 0x03, 0x02, 0x01, 0x02];
        assert!(!says(refused.to_vec()));

        let whole = answer(0, SHA256, &HASH, &[&ours]);
        for broken in [
            &b"<html>Down for maintenance</html>"[..],
            &whole[..whole.len() - 1],
            &[0x30, 0x05, 0x30, 0x03, 0x02, 0x01, 0x00],
            &[0; LARGEST],
            b"",
        ] {
            assert!(answers(broken, &HASH, &NUMBER).is_err());
        }
    }

    #[test]
    fn a_request_says_no_more_than_the_hash_and_a_number() {
        let sent = request(&HASH, NUMBER);
        assert_eq!(usize::from(sent[1]) + 2, sent.len());
        assert!(Any::from_der(&sent).is_ok());
        for _ in 0..64 {
            // As short as DER wants a number that is not negative.
            assert!((0x40..0x80).contains(&number()[0]));
        }
        assert_ne!(number(), number());
    }
}
