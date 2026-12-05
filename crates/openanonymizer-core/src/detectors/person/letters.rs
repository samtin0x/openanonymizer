//! Names in letters and messages: after a greeting ("Dear Ms Novak,", "Hola Ana:", "山田様"), after or under a
//! closing ("Best regards,\nAnna Berg", "Thanks, Jo", "김민수 드림"), under a `--` signature line, and alone on a
//! line at the end of a letter.
use super::fields::lines;
use super::labels::words;
use super::shape::name_prefix;
use super::veto::{not_a_name, rejected};
use super::vocab::{blank, collect, fold_prefix, fold_word, is_unspaced, is_word_char, skip_ws, VOCAB};
use crate::matching::Rx;
use crate::text::Text;
use std::sync::LazyLock;

static SALUTATION_CJK: LazyLock<Rx> = crate::rule!("person.salutation_cjk");
static SALUTATION_ZH: LazyLock<Rx> = crate::rule!("person.salutation_zh");
static SALUTATION_ZH_TITLE: LazyLock<Rx> = crate::rule!("person.salutation_zh_title");
static CLOSING_CJK: LazyLock<Rx> = crate::rule!("person.closing_cjk");

/// The longest first word of a greeting, in characters ("lugupeetud").
const MAX_GREETING_WORD: usize = 14;

/// Generic addressees of a CJK salutation (お客様, 고객님).
const CJK_GENERIC: &[&str] = &["お客", "고객", "客户", "用户", "会员", "회원"];

fn word_count(ch: &[char], a: usize, b: usize) -> usize {
    words(&collect(&ch[a..b])).count()
}

fn any_addressee(name: &str) -> bool {
    words(name).any(|w| VOCAB.addressees.has(&fold_word(w)))
}

/// The words of a line at the start of a greeting: split at spaces, `,`, `!`, `:` and `،`.
fn greeting_words(ch: &[char], a: usize, b: usize) -> Vec<(usize, usize)> {
    let stop = |c: char| c.is_whitespace() || ",!:،".contains(c);
    let mut out = vec![];
    let mut i = a;
    while i < b {
        if stop(ch[i]) {
            i += 1;
            continue;
        }
        let s = i;
        while i < b && !stop(ch[i]) {
            i += 1;
        }
        out.push((s, i));
    }
    out
}

/// "Dear Ms Novak,", "Hallo Anna!", "Hola Ana:": a greeting at the start of a line, then a name that ends the line or
/// is followed by punctuation.
fn salutation(ch: &[char], (ls, le): (usize, usize)) -> Option<(usize, usize)> {
    let voc = &*VOCAB;
    let fold = |(a, b): (usize, usize)| fold_word(&collect(&ch[a..b]));
    let first = (ls..le.min(ls + 3)).find(|&i| !(ch[i].is_whitespace() || ",!:،".contains(ch[i])))?;
    let first_end = (first..le).find(|&i| ch[i].is_whitespace() || ",!:،".contains(ch[i])).unwrap_or(le);
    if first_end - first > MAX_GREETING_WORD {
        return None;
    }
    if !voc.greetings.has(&fold((first, first_end))) {
        return None;
    }
    let ws = greeting_words(ch, ls, le);
    let skipped =
        ws.iter().take(3).take_while(|&&w| voc.greetings.has(&fold(w)) || voc.greeting_times.has(&fold(w))).count();
    let &(st, _) = ws.get(skipped)?;
    let (start, end) = name_prefix(ch, st, le)?;
    let rest = collect(&ch[end..le]);
    let rest = rest.trim();
    let name = collect(&ch[start..end]);
    let ok = rest.chars().next().is_none_or(|c| ",!:،;—–-".contains(c));
    (ok && !rejected(&name, "") && !any_addressee(&name)).then_some((start, end))
}

/// 山田様, 김민수님께, 尊敬的王先生: a CJK name before an honorific suffix, in the first lines.
fn salutation_cjk(text: &Text, (ls, le): (usize, usize)) -> Option<(usize, usize)> {
    for rx in [&*SALUTATION_CJK, &*SALUTATION_ZH, &*SALUTATION_ZH_TITLE] {
        let Some(m) = rx.find_anchored(text, ls, le) else { continue };
        let (a, b) = m.named("n")?;
        let n = text.sub(a, b);
        let generic = CJK_GENERIC.iter().any(|g| n.starts_with(g)) || VOCAB.addressees.has_raw(n);
        return (!rejected(n, "") && !generic).then_some((a, b));
    }
    None
}

/// A closing at the start of `ls..le` ("Best regards", "Mit freundlichen Grüßen"): the end of the phrase, the end
/// of the punctuation and spaces after it, and whether there was punctuation.
pub(crate) fn closing(ch: &[char], ls: usize, le: usize) -> Option<(usize, usize, bool)> {
    let p = (ls..le).find(|&i| !(ch[i].is_whitespace() || "-–—".contains(ch[i])))?;
    let end = VOCAB.closings.starting(ch[p]).find_map(|c| {
        fold_prefix(ch, p, le, c).filter(|&e| e == le || !is_word_char(ch[e]) || c.iter().any(|&x| is_unspaced(x)))
    })?;
    let mut i = skip_ws(ch, end, le);
    let punct = (i..le).take_while(|&k| ",!.;:–—-".contains(ch[k])).count();
    i = skip_ws(ch, i + punct, le);
    Some((end, i, punct > 0))
}

/// The closing line's own rest is 1-3 lower-case words ("Pozdrawiam serdecznie", "Ευχαριστώ πολύ,").
fn closing_words(ch: &[char], a: usize, b: usize) -> bool {
    let rest = collect(&ch[a..b]);
    let r = rest.trim();
    if r.is_empty() {
        return true;
    }
    let ends = r.ends_with([',', '!', '.']) || r.chars().next().is_some_and(char::is_alphabetic);
    words(r).count() <= 3 && name_prefix(ch, a, b).is_none() && ends && r.chars().next().is_some_and(char::is_lowercase)
}

/// A name after a closing: on the same line after a separator ("Thanks, Jo"), or on one of the next two lines.
fn after_closing(ch: &[char], lines: &[(usize, usize)], li: usize) -> Option<(usize, usize)> {
    let (ls, le) = lines[li];
    let (phrase_end, rest, punct) = closing(ch, ls, le)?;
    if word_count(ch, ls, le) > 8 {
        return None;
    }
    if !closing_words(ch, rest, le) {
        let dash = (phrase_end..le).find(|&i| !ch[i].is_whitespace()).is_some_and(|i| "–—-".contains(ch[i]));
        if !(punct || dash) {
            return None;
        }
        let (a, b) = name_prefix(ch, rest, le)?;
        let tail = collect(&ch[b..le]);
        let name = collect(&ch[a..b]);
        let ok = tail.trim_matches([' ', '.', '!']).is_empty() && !rejected(&name, "") && !any_addressee(&name);
        return ok.then_some((a, b));
    }
    let k = (li + 1..lines.len()).find(|&k| ch[lines[k].0..lines[k].1].iter().any(|c| !c.is_whitespace()))?;
    if k - li > 2 {
        return None;
    }
    let (ns, ne) = lines[k];
    let st = (ns..ne).find(|&i| !" -–—*_".contains(ch[i])).unwrap_or(ne);
    let (a, b) = name_prefix(ch, st, ne)?;
    if word_count(ch, ns, ne) > 6 {
        return None;
    }
    let tail = collect(&ch[b..ne]);
    let t = tail.trim();
    let ok = t.chars().next().is_none_or(|c| ",|(–—-/".contains(c)) && !not_a_name(ch, a, b, ne);
    ok.then_some((a, b))
}

/// A name under a `--` line, or after `-- ` on one of the last lines.
fn dash_signature(ch: &[char], lines: &[(usize, usize)], li: usize) -> Option<(usize, usize)> {
    let (ls, le) = lines[li];
    let s = (ls..le).find(|&i| !ch[i].is_whitespace())?;
    let dash =
        if ch[s] == '-' && ch.get(s + 1) == Some(&'-') { 2 } else { usize::from(ch[s] == '—' || ch[s] == '–') };
    if dash == 0 {
        return None;
    }
    let after = s + dash;
    if ch[after..le].iter().all(|c| c.is_whitespace()) {
        let &(ns, ne) = lines.get(li + 1)?;
        if lines.len() - li > 6 {
            return None;
        }
        let st = (ns..ne).find(|&i| !ch[i].is_whitespace()).unwrap_or(ne);
        let (a, b) = name_prefix(ch, st, ne)?;
        let ok = word_count(ch, ns, ne) <= 5 && collect(&ch[b..ne]).trim_matches([' ', ',']).is_empty();
        return (ok && !not_a_name(ch, a, b, b)).then_some((a, b));
    }
    if lines.len() - li > 3 || (ch[after] == ' ' && ch.get(after + 1).is_none_or(|c| c.is_whitespace())) {
        return None;
    }
    let st = after + usize::from(ch[after] == ' ');
    let (a, b) = name_prefix(ch, st, le)?;
    let ok = collect(&ch[b..le]).trim_matches([' ', ',', '.']).is_empty();
    (ok && !not_a_name(ch, a, b, b)).then_some((a, b))
}

/// The sender's name alone on a line at the end of a letter (one with a greeting or a closing).
fn signature_block(ch: &[char], lines: &[(usize, usize)]) -> Option<(usize, usize)> {
    let filled: Vec<usize> = (0..lines.len()).filter(|&i| !blank(ch, lines[i].0, lines[i].1)).collect();
    if filled.len() < 3 {
        return None;
    }
    for &k in &filled[filled.len() - 3..] {
        let (ls, le) = lines[k];
        let prev = lines[k.saturating_sub(1)];
        if k == 0 || (!blank(ch, prev.0, prev.1) && closing(ch, prev.0, prev.1).is_none()) {
            continue;
        }
        if filled.iter().filter(|&&i| i > k).any(|&i| long_or_sentence(ch, lines[i])) {
            continue;
        }
        let st = (ls..le).find(|&i| !" -–—*_".contains(ch[i])).unwrap_or(le);
        let Some((a, b)) = name_prefix(ch, st, le) else { continue };
        let first = words(&collect(&ch[ls..le])).next().map(fold_word).unwrap_or_default();
        let ok = collect(&ch[b..le]).trim_matches([' ', ',', '.']).is_empty()
            && word_count(ch, ls, le) <= 4
            && !not_a_name(ch, a, b, b)
            && (word_count(ch, a, b) >= 2 || ch[ls..le].iter().any(|&c| is_unspaced(c)))
            && closing(ch, ls, le).is_none()
            && !VOCAB.greetings.has(&first);
        if ok {
            return Some((a, b));
        }
    }
    None
}

/// A line after a signature that rules it out: more than six words, or a sentence (not a `---` rule).
fn long_or_sentence(ch: &[char], (a, b): (usize, usize)) -> bool {
    let s = collect(&ch[a..b]);
    let t = s.trim();
    words(t).count() > 6 || (t.ends_with(['.', '!', '?']) && !(t.starts_with("--") || t.starts_with("___")))
}

/// The names of the letter conventions in `text`.
pub(crate) fn letter_names(text: &Text) -> Vec<(usize, usize)> {
    let ch = text.chars();
    let lines = lines(ch);
    let mut out = vec![];
    for (li, &line) in lines.iter().enumerate() {
        out.extend(salutation(ch, line));
        if li <= 3 && ch[line.0..line.1].iter().any(|&c| is_unspaced(c)) {
            out.extend(salutation_cjk(text, line));
        }
        if blank(ch, line.0, line.1) {
            continue;
        }
        out.extend(after_closing(ch, &lines, li));
        let unspaced = ch[line.0..line.1].iter().any(|&c| is_unspaced(c));
        if let Some(m) = unspaced.then(|| CLOSING_CJK.find(text, line.0, line.1)).flatten() {
            if let Some((a, b)) = m.named("n").filter(|&(a, b)| !rejected(text.sub(a, b), "")) {
                out.push((a, b));
            }
        }
        out.extend(dash_signature(ch, &lines, li));
    }
    if !out.is_empty() {
        out.extend(signature_block(ch, &lines));
    }
    out.sort_unstable();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(s: &str) -> Vec<String> {
        let t = Text::new(s);
        letter_names(&t).into_iter().map(|(a, b)| t.sub(a, b).to_owned()).collect()
    }

    #[test]
    fn greetings_and_closings() {
        assert_eq!(names("Hi Priya,\n\nThe slides are ready.\n\nCheers,\nTom"), ["Priya", "Tom"]);
        assert_eq!(
            names("Sehr geehrte Frau Weber,\n\nanbei die Unterlagen.\n\nMit freundlichen Grüßen\nJonas Brandt"),
            ["Frau Weber", "Jonas Brandt"]
        );
        assert_eq!(names("Thanks, Priya"), ["Priya"]);
        assert_eq!(names("山田様\n\nよろしくお願いします。"), ["山田"]);
        assert_eq!(names("감사합니다.\n김민수 드림"), ["김민수"]);
    }

    #[test]
    fn collective_addressees_and_teams_are_not_names() {
        assert!(names("Dear Customer,\n\nYour order shipped.\n\nKind regards,\nCustomer Service Team").is_empty());
        assert!(names("Hi there,\n\nThanks for signing up!\n\nCheers,\nThe Spotify Team").is_empty());
        assert!(names("Guten Morgen,\nalles gut.").is_empty());
    }
}
