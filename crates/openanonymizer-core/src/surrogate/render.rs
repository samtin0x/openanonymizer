//! Writing a surrogate in the layout of each occurrence: the same separators, spacing, case and digit script as
//! the text it replaces.
use openanonymizer_stdnum::unicode::decimal_value;

/// How a surrogate is written over an occurrence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Render {
    /// Letter for letter and digit for digit over the occurrence's letters and digits, the rest kept.
    Slots,
    /// The local part takes the occurrence's case; the domain is written in lower case.
    Email,
    /// The first run of digits of the occurrence is replaced (an age, keeping its unit).
    DigitRun,
    /// Written as generated.
    Plain,
}

/// Which piece of a value an occurrence holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Piece {
    /// The whole value, or the start of a value split across two messages.
    Head,
    /// The rest of a value split across two messages (`<TYPE>_CONT`).
    Tail,
}

#[derive(Clone, Copy)]
enum Case {
    Upper,
    Lower,
}

/// The surrogate `surrogate` of `original` written over the occurrence `raw`.
/// A value split across two messages is cut where it was cut when written slot by slot; otherwise the whole
/// surrogate goes on its head piece and its tail piece is left empty.
pub(crate) fn render(how: Render, raw: &str, original: &str, surrogate: &str, piece: Piece) -> String {
    if piece == Piece::Tail && how != Render::Slots {
        return String::new();
    }
    let written = match how {
        Render::Slots => slots(raw, original, surrogate, piece),
        Render::Email => Some(email(raw, surrogate)),
        Render::DigitRun => digit_run(raw, surrogate),
        Render::Plain => None,
    };
    written.unwrap_or_else(|| surrogate.to_owned())
}

/// Zero-width characters and the soft hyphen: an obfuscation the surrogate does not reproduce.
fn invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\u{AD}')
}

/// A letter or digit as compared across forms: a decimal digit of any script as its ASCII digit, a letter in
/// capitals; None for a separator.
fn normal(c: char) -> Option<char> {
    if let Some(d) = c.to_digit(10).or_else(|| decimal_value(c)) {
        return char::from_digit(d, 10);
    }
    c.is_alphanumeric().then(|| c.to_uppercase().next().unwrap_or(c))
}

/// The surrogate written slot by slot over the letters and digits of `raw`. When `raw` holds more or fewer of them
/// than the surrogate, the original's letters and digits are looked for in it (a phone number after an
/// international prefix such as "00", kept as written, or before an extension, whose digits are then written with
/// the surrogate's, its words kept) or it in them (one piece of a split value); None when neither fits.
fn slots(raw: &str, original: &str, surrogate: &str, piece: Piece) -> Option<String> {
    let mut out: Vec<char> = raw.chars().filter(|&c| !invisible(c)).collect();
    let at: Vec<usize> = (0..out.len()).filter(|&i| normal(out[i]).is_some()).collect();
    let written: Vec<char> = at.iter().filter_map(|&i| normal(out[i])).collect();
    let value: Vec<char> = original.chars().filter_map(normal).collect();
    let fake: Vec<char> = surrogate.chars().filter(char::is_ascii_alphanumeric).collect();
    let (first, from, count) = if written.len() == fake.len() {
        (0, 0, fake.len())
    } else if value.len() != fake.len() {
        return None;
    } else if let Some(start) = find(&written, &value, Piece::Head) {
        (start, 0, fake.len())
    } else {
        (0, find(&value, &written, piece)?, written.len())
    };
    let case = dominant_case(&out);
    for k in 0..count {
        let slot = at[first + k];
        out[slot] = fill(out[slot], fake[from + k], case);
    }
    let mut spare = fake.iter().copied().filter(char::is_ascii_digit).cycle().skip(fake.len() / 2);
    for (k, &slot) in at.iter().enumerate().skip(first + count) {
        if written[k].is_ascii_digit() {
            out[slot] = fill(out[slot], spare.next().unwrap_or('0'), case);
        }
    }
    Some(out.into_iter().collect())
}

/// Where `needle` occurs in `hay`: its first occurrence for a head piece, its last for a tail piece.
fn find(hay: &[char], needle: &[char], piece: Piece) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    let mut starts = (0..=hay.len() - needle.len()).filter(|&p| hay[p..p + needle.len()] == *needle);
    match piece {
        Piece::Head => starts.next(),
        Piece::Tail => starts.next_back(),
    }
}

/// Lower case when the occurrence's letters are all lower case, else capitals.
fn dominant_case(chars: &[char]) -> Case {
    let lower = chars.iter().any(|c| c.is_lowercase());
    let upper = chars.iter().any(|c| c.is_uppercase());
    if lower && !upper {
        Case::Lower
    } else {
        Case::Upper
    }
}

/// The surrogate character `s` in place of the occurrence's character `r`: a digit in `r`'s script, a letter in
/// `r`'s case. A look-alike letter standing for a digit becomes a plain digit.
fn fill(r: char, s: char, case: Case) -> char {
    if let Some(d) = s.to_digit(10) {
        let script = r.to_digit(10).or_else(|| decimal_value(r)).and_then(|v| char::from_u32(r as u32 - v + d));
        return script.unwrap_or(s);
    }
    let lower = if r.is_lowercase() {
        true
    } else if r.is_uppercase() {
        false
    } else {
        matches!(case, Case::Lower)
    };
    if lower {
        s.to_ascii_lowercase()
    } else {
        s.to_ascii_uppercase()
    }
}

/// `surrogate` with the case of `raw`, character by character, when both have the same length.
pub(crate) fn transfer_case(raw: &str, surrogate: &str) -> String {
    if raw.chars().count() != surrogate.chars().count() {
        return surrogate.to_owned();
    }
    raw.chars().zip(surrogate.chars()).map(|(r, s)| if r.is_uppercase() { s.to_ascii_uppercase() } else { s }).collect()
}

/// An e-mail surrogate with the local part in the case of the occurrence's.
fn email(raw: &str, surrogate: &str) -> String {
    match (raw.rsplit_once('@'), surrogate.rsplit_once('@')) {
        (Some((raw_local, _)), Some((local, domain))) => format!("{}@{domain}", transfer_case(raw_local, local)),
        _ => surrogate.to_owned(),
    }
}

/// `raw` with its first run of decimal digits replaced by `surrogate`.
fn digit_run(raw: &str, surrogate: &str) -> Option<String> {
    let is_digit = |c: char| c.is_ascii_digit() || decimal_value(c).is_some();
    let start = raw.find(is_digit)?;
    let end = raw[start..].find(|c: char| !is_digit(c)).map_or(raw.len(), |n| start + n);
    Some(format!("{}{surrogate}{}", &raw[..start], &raw[end..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(raw: &str, original: &str, surrogate: &str) -> String {
        render(Render::Slots, raw, original, surrogate, Piece::Head)
    }

    #[test]
    fn slots_keep_separators_case_and_script() {
        assert_eq!(slot("+34 612 345 678", "+34612345678", "+34987654321"), "+34 987 654 321");
        assert_eq!(slot("es91 2100 0418", "ES9121000418", "ES0712345678"), "es07 1234 5678");
        assert_eq!(slot("00:1a:2b:3c:4d:5e", "001A2B3C4D5E", "02FF00AB12CD"), "02:ff:00:ab:12:cd");
        assert_eq!(slot("\u{ff10}\u{ff15}53", "0553", "1234"), "\u{ff11}\u{ff12}34");
        assert_eq!(slot("\u{661}\u{662}", "12", "98"), "\u{669}\u{668}");
    }

    #[test]
    fn slots_drop_invisible_characters_and_look_alikes() {
        assert_eq!(slot("Y4O6l927A", "Y4061927A", "X1234567L"), "X1234567L");
        assert_eq!(slot("RS\u{200b}SM", "RSSM", "ABCD"), "ABCD");
    }

    #[test]
    fn slots_find_the_value_inside_a_longer_occurrence_or_a_piece_inside_the_value() {
        assert_eq!(slot("020 7946 0958 ext. 214", "02079460958", "02012345678"), "020 1234 5678 ext. 345");
        assert_eq!(slot("0034 612 345 678", "+34612345678", "+34987654321"), "0034 987 654 321", "prefix kept");
        assert_eq!(slot("011 44 7911 123456", "+447911123456", "+447000111222"), "011 44 7000 111222");
        assert_eq!(slot("00 34 612 345 678 x 12", "+34612345678", "+34987654321"), "00 34 987 654 321 x 65");
        assert_eq!(slot("DE89 3704", "DE89370400440532013000", "DE11222233334444555566"), "DE11 2222");
        let tail =
            render(Render::Slots, "0532 0130 00", "DE89370400440532013000", "DE11222233334444555566", Piece::Tail);
        assert_eq!(tail, "4444 5555 66");
        assert_eq!(slot("four one", "41", "52"), "52", "no slots in common: written as generated");
    }

    #[test]
    fn other_renderings() {
        assert_eq!(
            render(
                Render::Email,
                "Ana.Garcia@Gmail.com",
                "ana.garcia@gmail.com",
                "ofu.kelamu@gmail.example",
                Piece::Head
            ),
            "Ofu.Kelamu@gmail.example"
        );
        assert_eq!(render(Render::DigitRun, "46 years", "46", "40-49", Piece::Head), "40-49 years");
        assert_eq!(render(Render::Plain, "14.03.1982", "14.03.1982", "1982", Piece::Head), "1982");
        assert_eq!(render(Render::Plain, "1982", "14.03.1982", "1982", Piece::Tail), "");
        assert_eq!(render(Render::Email, "lopez@gmail.com", "ana.lopez@gmail.com", "ofu@kel.example", Piece::Tail), "");
    }
}
