//! The spoken view: spelled-out digit words ("four one one") become digits.

use crate::matching::Rx;
use crate::rule;
use crate::rules;
use crate::text::chars;
use crate::text::views::View;
use crate::text::Text;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

static DIGIT_WORDS: LazyLock<HashMap<String, String>> = LazyLock::new(|| rules::words("views.digit_words"));
static RUN: LazyLock<Rx> = rule!("views.run");
static TOK: LazyLock<Rx> = rule!("views.tok");
static HAS_WORD: LazyLock<Rx> = rule!("views.has_word");

/// None when the text has no spelled-out digit run.
pub fn spoken_view(t: &Text) -> Option<View> {
    HAS_WORD.find(t, 0, t.len())?;
    let mut out = String::new();
    let mut starts: Vec<usize> = vec![];
    let mut ends: Vec<usize> = vec![];
    let mut pos = 0usize;
    let mut found = false;
    let copy = |a: usize, b: usize, out: &mut String, starts: &mut Vec<usize>, ends: &mut Vec<usize>| {
        out.push_str(t.sub(a, b));
        starts.extend(a..b);
        ends.extend((a + 1)..=b);
    };
    for run in RUN.find_all(t, 0, t.len()) {
        // the run's tokens, on the run's own text: lookarounds see only the run
        let rt = Text::new(run.as_str(t));
        let toks = TOK.find_all(&rt, 0, rt.len());
        let nwords = toks.iter().filter(|m| DIGIT_WORDS.contains_key(&m.as_str(&rt).to_lowercase())).count();
        if nwords < 2 {
            continue;
        }
        found = true;
        copy(pos, run.start, &mut out, &mut starts, &mut ends);
        let mut prev_digit: Option<bool> = None;
        for tk in &toks {
            let word = tk.as_str(&rt);
            let d = DIGIT_WORDS.get(&word.to_lowercase());
            let is_digit = d.is_some() || chars::all_digits(word.chars());
            let (a, b) = (run.start + tk.start, run.start + tk.end);
            if let Some(pd) = prev_digit {
                if !(is_digit && pd) {
                    out.push(' ');
                    starts.push(a);
                    ends.push(a);
                }
            }
            let piece: String = match d {
                Some(d) => d.clone(),
                None => {
                    if word.chars().count() == 1 {
                        word.to_uppercase()
                    } else {
                        word.to_string()
                    }
                }
            };
            // one output character per view position
            for _ in piece.chars() {
                starts.push(a);
                ends.push(b);
            }
            out.push_str(&piece);
            prev_digit = Some(is_digit);
        }
        pos = run.end;
    }
    if !found {
        return None;
    }
    copy(pos, t.len(), &mut out, &mut starts, &mut ends);
    let text = Text::new(&out);
    debug_assert_eq!(text.len(), starts.len());
    Some(View { text, starts: Some(starts), ends: Some(ends), changed: HashSet::new(), regroup: HashSet::new() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::views::tests::assert_maps_back;

    #[test]
    fn spoken_view_is_none_without_a_spelled_out_run() {
        assert!(spoken_view(&Text::new("no numbers here")).is_none());
        // a single digit word is not a run
        assert!(spoken_view(&Text::new("one apple and a pear")).is_none());
    }

    #[test]
    fn spoken_view_turns_digit_words_into_digits() {
        let t = Text::new("call four one one one two now");
        let v = spoken_view(&t).expect("a run of digit words");
        assert_eq!(v.text.as_str(), "call 41112 now");
        assert_maps_back(&v, &t);
        // each digit maps back to its word
        assert_eq!(t.sub(v.starts.as_ref().unwrap()[5], v.ends.as_ref().unwrap()[5]), "four");
        assert_eq!(v.span(5, 10), (5, 25), "the digits span the words 'four' .. 'two'");
        assert_eq!(t.sub(5, 25), "four one one one two");
    }

    #[test]
    fn spoken_view_keeps_a_trailing_letter_as_a_separate_token() {
        let t = Text::new("four eight two one three zero six seven F");
        let v = spoken_view(&t).unwrap();
        assert_eq!(v.text.as_str(), "48213067 F");
        assert_maps_back(&v, &t);
        assert_eq!(v.span(0, v.text.len()), (0, t.len()));
    }
}
