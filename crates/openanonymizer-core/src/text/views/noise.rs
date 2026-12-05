//! The noise view: group separators, zero-width characters, lookalike letters inside digit runs and numbers
//! wrapped over a line break are normalised away.

use crate::matching::Rx;
use crate::text::chars;
use crate::text::views::View;
use crate::text::Text;
use crate::{rule, rx};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

static NOISY: LazyLock<Rx> = rule!("views.noisy");
static GROUPS: LazyLock<Rx> = rule!("views.groups");
static TOKEN_RUN: LazyLock<Rx> = rule!("views.token_run");
static IPV4: LazyLock<Rx> = rule!("views.ipv4");
static DATE: LazyLock<Rx> = rule!("views.date");
static NEWLINE: LazyLock<Rx> = rx!(r"\r?\n");

/// Whether a real IPv4 address or calendar date starts at `s[i]`: its separators are not group separators.
///
/// # Panics
/// Never: the IPv4 rule's four groups are mandatory and the date rule's fields are short decimal numbers.
#[must_use]
pub fn not_grouped(s: &Text, i: usize) -> bool {
    if let Some(m) = IPV4.find_anchored(s, i, s.len()) {
        let is_address = (1..=4).all(|k| {
            let (a, b) = m.group(k).expect("the IPv4 rule has four mandatory groups");
            let octet = s.sub(a, b);
            chars::parse_decimal(octet).is_some_and(|v| v <= 255) && (octet == "0" || !octet.starts_with('0'))
        });
        if is_address {
            return true;
        }
    }
    let Some(m) = DATE.find_anchored(s, i, s.len()) else { return false };
    let group = |k: usize| m.group(k).map_or("", |(a, b)| s.sub(a, b));
    let number = |k: usize| chars::parse_decimal(group(k)).expect("the date rule's fields are short decimal numbers");
    let (first, last) = (group(1).chars().count(), group(4).chars().count());
    let (year, mut month, mut day);
    if first == 4 && last <= 2 {
        (year, month, day) = (number(1), number(3), number(4));
    } else if (last == 2 || last == 4) && first <= 2 {
        (year, month, day) = (number(4), number(3), number(1));
        if month > 12 && day <= 12 {
            std::mem::swap(&mut month, &mut day);
        }
    } else {
        return false;
    }
    (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && (year.to_string().len() == 2 || (1900..=2100).contains(&year))
}

fn spaces_map(c: char) -> char {
    match c {
        '\u{a0}' | '\u{202f}' | '\u{2007}' | '\u{2009}' | '\u{200a}' | '\u{2002}' | '\u{2003}' | '\u{2004}'
        | '\u{2005}' | '\u{2006}' | '\u{2008}' | '\u{3000}' => ' ',
        '\u{ff0d}' | '\u{2212}' => '-',
        '\u{ff0e}' => '.',
        '\u{ff0f}' => '/',
        '\u{ff1a}' => ':',
        c => c,
    }
}

fn is_zw(c: char) -> bool {
    matches!(c, '\u{feff}' | '\u{2060}' | '\u{200d}' | '\u{200b}' | '\u{ad}' | '\u{200c}')
}

fn look(c: char) -> Option<char> {
    match c {
        'O' | 'o' => Some('0'),
        'l' | 'I' => Some('1'),
        _ => None,
    }
}

#[inline]
/// The noise view of `text`, or `None` when nothing in it would change.
pub fn noise_view(text: &Text) -> Option<View> {
    NOISY.find(text, 0, text.len())?;
    let mut edits = Edits::new(text);
    edits.join_wrapped_numbers();
    let kept = edits.kept();
    edits.repair_lookalikes(&kept);
    edits.drop_group_separators(text, &kept);
    edits.into_view()
}

/// The edits of the noise view, by position in the input.
struct Edits {
    /// The input with its spaces, dashes, dots, slashes and colons of other widths mapped to ASCII.
    chars: Vec<char>,
    /// Positions left out of the view.
    drop: Vec<bool>,
    /// Look-alike letters and the digits that replace them.
    replace: HashMap<usize, char>,
    /// Positions whose character the view changes or leaves out.
    changed: HashSet<usize>,
    /// Separators dropped only to regroup the digits around them.
    regroup: HashSet<usize>,
}

/// The characters the line-break joining kept, with their positions in the input.
struct Kept {
    positions: Vec<usize>,
    text: Text,
}

impl Edits {
    /// Maps the spaces and punctuation of other widths and drops the zero-width characters.
    fn new(text: &Text) -> Self {
        let chars: Vec<char> = text.chars().iter().map(|&c| spaces_map(c)).collect();
        let mut changed: HashSet<usize> = (0..chars.len()).filter(|&i| chars[i] != text.ch(i)).collect();
        let drop: Vec<bool> = chars.iter().map(|&c| is_zw(c)).collect();
        changed.extend((0..chars.len()).filter(|&i| drop[i]));
        Edits { chars, drop, replace: HashMap::new(), changed, regroup: HashSet::new() }
    }

    fn is_part_of_token(&self, i: usize) -> bool {
        self.drop[i] || self.chars[i].is_ascii_alphanumeric()
    }

    /// Drops a line break inside a number wrapped over two lines: a run of letters and digits on each side, at
    /// least two characters each and six together, with a digit next to the break and a digit in each run. A run
    /// without a digit is a word (the label or text of the next line, "Datum", "Tel", "IBAN"), never the rest of
    /// the number, except for the capital letters that open a code whose next line holds its digits and closing
    /// letters (an Indian PAN "FDXPR" / "4392I").
    fn join_wrapped_numbers(&mut self) {
        let n = self.chars.len();
        let text = Text::from_chars(&self.chars);
        for m in NEWLINE.find_all(&text, 0, n) {
            let Some(a) = (0..m.start).rev().find(|&i| !self.drop[i]) else { continue };
            let Some(b) = (m.end..n).find(|&i| !self.drop[i]) else { continue };
            let (before, after) = (self.chars[a], self.chars[b]);
            if !(before.is_ascii_alphanumeric() && after.is_ascii_alphanumeric())
                || !(chars::is_digit(before) || chars::is_digit(after))
            {
                continue;
            }
            let left: Vec<usize> = (0..=a).rev().take_while(|&i| self.is_part_of_token(i)).collect();
            let right: Vec<usize> = (b..n).take_while(|&i| self.is_part_of_token(i)).collect();
            if left.len() < 2 || right.len() < 2 || left.len() + right.len() < 6 {
                continue;
            }
            if !self.joins(&left, &right) {
                continue;
            }
            self.drop[m.start..m.end].fill(true);
            self.changed.extend(m.start..m.end);
        }
    }

    /// Whether the runs `left` (from the break backwards) and `right` (from the break on) are one wrapped code:
    /// a digit in each, or a code prefix of at most five capitals on the left, standing on its own, and digits and
    /// letters on the right.
    fn joins(&self, left: &[usize], right: &[usize]) -> bool {
        let has = |run: &[usize], f: fn(char) -> bool| run.iter().any(|&i| f(self.chars[i]));
        if has(left, chars::is_digit) {
            return has(right, chars::is_digit);
        }
        let first = left[left.len() - 1];
        let alone = first == 0 || !chars::is_alphabetic(self.chars[first - 1]);
        left.len() <= 5
            && alone
            && left.iter().all(|&i| self.chars[i].is_ascii_uppercase())
            && has(right, chars::is_digit)
            && has(right, chars::is_alphabetic)
    }

    fn kept(&self) -> Kept {
        let positions: Vec<usize> = (0..self.chars.len()).filter(|&i| !self.drop[i]).collect();
        let kept_chars: Vec<char> = positions.iter().map(|&i| self.chars[i]).collect();
        Kept { positions, text: Text::from_chars(&kept_chars) }
    }

    /// Reads `O`, `o`, `l` and `I` as digits in a token of at least five digits and at most three such letters.
    fn repair_lookalikes(&mut self, kept: &Kept) {
        let joined = &kept.text;
        for m in TOKEN_RUN.find_all(joined, 0, joined.len()) {
            let token = joined.slice(m.start, m.end);
            let letters: Vec<char> = token.iter().copied().filter(|&c| !chars::is_digit(c)).collect();
            let digits = token.iter().filter(|&&c| chars::is_digit(c)).count();
            if letters.is_empty() || digits < 5 || letters.iter().any(|&c| look(c).is_none()) || letters.len() > 3 {
                continue;
            }
            for (k, &c) in token.iter().enumerate() {
                if let Some(d) = look(c) {
                    self.replace.insert(kept.positions[m.start + k], d);
                    self.changed.insert(kept.positions[m.start + k]);
                }
            }
        }
    }

    /// Drops the separators of digit groups ("4417 1234 5678", "12.345.678-9"), unless the groups form an IPv4
    /// address or a date.
    fn drop_group_separators(&mut self, text: &Text, kept: &Kept) {
        let joined = &kept.text;
        // positions changed for a reason other than a space of another width
        let other: HashSet<usize> =
            self.changed.iter().copied().filter(|&i| !(self.chars[i] == ' ' && text.ch(i) != ' ')).collect();
        for m in GROUPS.find_all(joined, 0, joined.len()) {
            let Some((from, to)) = digit_groups(joined, m.start, m.as_str(joined)) else { continue };
            for (k, &i) in kept.positions.iter().enumerate().take(to).skip(from) {
                if " .-/".contains(joined.ch(k)) {
                    self.drop[i] = true;
                    self.changed.insert(i);
                    if !other.contains(&i) {
                        self.regroup.insert(i);
                    }
                }
            }
        }
    }

    fn into_view(self) -> Option<View> {
        if self.changed.is_empty() {
            return None;
        }
        let mut out = String::new();
        let mut starts = vec![];
        let mut ends = vec![];
        for (i, &c) in self.chars.iter().enumerate() {
            if self.drop[i] {
                continue;
            }
            out.push(*self.replace.get(&i).unwrap_or(&c));
            starts.push(i);
            ends.push(i + 1);
        }
        let (changed, regroup) = (self.changed, self.regroup);
        Some(View { text: Text::from(out), starts: Some(starts), ends: Some(ends), changed, regroup })
    }
}

/// The span `from..to` of `joined` covered by the digit groups of a `GROUPS` match at `start`: at least three
/// groups and six digits, every group but a final capital with a digit, and not an IPv4 address or a date.
fn digit_groups(joined: &Text, start: usize, found: &str) -> Option<(usize, usize)> {
    let sub = Text::new(found);
    let mut groups: Vec<(usize, usize)> =
        TOKEN_RUN.find_all(&sub, 0, sub.len()).iter().map(|g| (g.start + start, g.end + start)).collect();
    let has_digit = |a: usize, b: usize| joined.slice(a, b).iter().any(|&c| chars::is_digit(c));
    while let Some(&(a, b)) = groups.last() {
        if !has_digit(a, b) && !(b - a == 1 && chars::is_upper(joined.ch(a))) {
            groups.pop();
        } else {
            break;
        }
    }
    if groups.len() < 3 {
        return None;
    }
    let (from, to) = (groups[0].0, groups[groups.len() - 1].1);
    let digits = joined.slice(from, to).iter().filter(|&&c| chars::is_digit(c)).count();
    if digits < 6 || groups[..groups.len() - 1].iter().any(|&(a, b)| !has_digit(a, b)) || not_grouped(joined, from) {
        return None;
    }
    Some((from, to))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::views::tests::{assert_maps_back, sorted};

    #[test]
    fn noise_view_is_none_for_clean_text() {
        for s in ["no digits here", "IP 192.168.10.1 on 2024-05-17", "call 0O1lI23 456"] {
            assert!(noise_view(&Text::new(s)).is_none(), "{s:?}");
        }
    }

    #[test]
    fn noise_view_drops_group_separators() {
        let t = Text::new("ID: 4821 3067 F");
        let v = noise_view(&t).unwrap();
        assert_eq!(v.text.as_str(), "ID: 48213067F");
        assert_eq!(sorted(&v.changed), [8, 13]);
        // only separators were dropped, so every change is a regrouping
        assert_eq!(sorted(&v.regroup), [8, 13]);
        assert_maps_back(&v, &t);
    }

    #[test]
    fn noise_view_fixes_lookalike_letters_inside_digit_runs() {
        let t = Text::new("code 12O45678");
        let v = noise_view(&t).unwrap();
        assert_eq!(v.text.as_str(), "code 12045678");
        assert_eq!(sorted(&v.changed), [7]);
        assert!(v.regroup.is_empty(), "a replaced letter is not a regrouping");
    }

    #[test]
    fn noise_view_drops_zero_width_characters() {
        let t = Text::new("ref 4821\u{200b}3067F");
        let v = noise_view(&t).unwrap();
        assert_eq!(v.text.as_str(), "ref 48213067F");
        assert_eq!(sorted(&v.changed), [8]);
        // the view's position 8 is the original's 9 (after the dropped U+200B)
        assert_eq!(v.span(8, 9), (9, 10));
    }

    #[test]
    fn noise_view_joins_a_number_wrapped_over_a_line_break() {
        let t = Text::new("acct 52817\n39046 end");
        let v = noise_view(&t).unwrap();
        assert_eq!(v.text.as_str(), "acct 5281739046 end");
        assert_eq!(v.span(5, 15), (5, 16), "the joined number covers the newline");
    }

    #[test]
    fn a_wrapped_number_never_takes_the_next_lines_word() {
        // the label or text of the next line is not the rest of the number, nor the text of the line before
        for s in [
            "EMSO: 1507987500213\nDatum rojstva",
            "OIB: 23019874651\nAdresa",
            "Tel. 06 12 34 56 78\nEmail",
            "Kontakt\n0612345678",
            "EXPERIÊNCIA\n2018 - 2021",
        ] {
            let t = Text::new(s);
            assert!(noise_view(&t).is_none_or(|v| v.text.as_str().contains('\n')), "{s:?}");
        }
        // a number wrapped between two digit groups, or with its letters on either line, is still joined
        for (s, want) in [
            ("acct 5281 7390\n4612 8873", "acct 5281 73904612 8873"),
            ("ref X74\n02918B", "ref X7402918B"),
            ("PAN FDKPR\n7193Q", "PAN FDKPR7193Q"),
        ] {
            assert_eq!(noise_view(&Text::new(s)).unwrap().text.as_str(), want, "{s:?}");
        }
    }

    #[test]
    fn not_grouped_recognises_ip_addresses_and_dates() {
        for (s, want) in [
            ("192.168.10.1", true),
            ("12.34.56.78", true),
            ("300.1.1.1", false), // an octet above 255
            ("01.2.3.4", false),  // a leading zero
            ("2024-05-17", true),
            ("17/05/2024", true),
            ("17.13.2024", false), // no month 13 (and the day cannot be the month)
        ] {
            assert_eq!(not_grouped(&Text::new(s), 0), want, "{s}");
        }
    }
}
