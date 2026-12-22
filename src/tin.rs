//! TINs of Contacts (W6.1, D-163): 9 digits, or 9 and the branch code.
//!
//! The BIR's branch code has been written with 3 digits and now has 5, so
//! the branch is kept as 5: 000 and 00000 are the same head office. This
//! says how a TIN is written, never that it is real: no official rule for a
//! check digit was found, and only the BIR can confirm one.

/// What someone who typed something else is told.
pub const NOT_A_TIN: &str = "Enter the TIN as 9 digits, or 9 digits and the branch code, for example 123-456-789-000. Excel may have dropped a zero at the start.";

/// The digits of a TIN typed with or without dashes and spaces; none when
/// it is not one.
#[must_use]
pub fn digits(typed: &str) -> Option<String> {
    let digits: String = typed
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '–'))
        .collect();
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    match digits.len() {
        9 => Some(digits),
        12..=14 => {
            let (taxpayer, branch) = digits.split_at(9);
            Some(format!("{taxpayer}{branch:0>5}"))
        }
        _ => None,
    }
}

/// A stored TIN as the BIR prints it: "123-456-789-00000".
#[must_use]
pub fn formatted(digits: &str) -> String {
    let groups = [
        digits.get(..3),
        digits.get(3..6),
        digits.get(6..9),
        digits.get(9..),
    ];
    groups
        .into_iter()
        .flatten()
        .filter(|group| !group.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::digits;

    #[test]
    fn a_tin_is_the_same_however_it_is_typed() {
        for typed in [
            "123-456-789-000",
            "123456789000",
            "123 456 789 00000",
            "123–456–789–0000",
            " 123-456-789-00000 ",
        ] {
            assert_eq!(digits(typed).as_deref(), Some("12345678900000"), "{typed}");
        }
        assert_eq!(digits("123-456-789").as_deref(), Some("123456789"));
        assert_eq!(digits("012-345-678-012").as_deref(), Some("01234567800012"));
    }

    #[test]
    fn a_stored_tin_reads_as_the_bir_prints_it() {
        assert_eq!(super::formatted("12345678900000"), "123-456-789-00000");
        assert_eq!(super::formatted("012345678"), "012-345-678");
    }

    #[test]
    fn anything_else_is_not_one() {
        for typed in [
            "",
            "-",
            "12345678",
            "1234567890",
            "12345678900",
            "123456789000000",
            "123-456-78O-000",
            "1.23457E+11",
            "١٢٣٤٥٦٧٨٩",
        ] {
            assert_eq!(digits(typed), None, "{typed}");
        }
    }
}
