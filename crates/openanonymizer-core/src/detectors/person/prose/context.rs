//! The person context of a given name standing alone: the cues before and after it.
use super::{Prose, Suffix, LISTS};
use crate::detectors::person::vocab::{collect, fold_word};
use crate::detectors::words::{one_space, Words};

/// Words after an English possessive name that make it a person ("Anna's off today", "Tom's been ill").
const STATE_WORDS: &[&str] =
    &["been", "going", "got", "gone", "not", "off", "sick", "ill", "away", "back", "out", "here", "there", "coming"];

impl Prose<'_> {
    /// The folded phrases of one to three words just before word `k`, in the same sentence: the words separated by
    /// single spaces, the last one followed by spaces and at most one `,` or `:`.
    pub(super) fn phrases_before(&self, k: usize) -> Vec<String> {
        let (ch, toks) = (self.ch, self.toks);
        let mut out = vec![];
        let mut words: Vec<String> = vec![];
        let mut next_start = toks[k].s;
        for j in (k.saturating_sub(3)..k).rev() {
            let gap = &ch[toks[j].e..next_start];
            let ok = if words.is_empty() {
                gap.iter().filter(|&&c| c == ',' || c == ':').count() <= 1
                    && gap.iter().all(|&c| c == ' ' || c == ',' || c == ':' || c == '\u{a0}')
                    && !gap.is_empty()
            } else {
                one_space(ch, toks[j].e, next_start)
            };
            if !ok {
                break;
            }
            words.insert(0, fold_word(&collect(&ch[toks[j].s..toks[j].e])));
            out.push(words.join(" "));
            next_start = toks[j].s;
        }
        out
    }

    /// The folded phrases of one and two words just after `end` (separated by single spaces), from word `next`.
    fn phrases_after(&self, next: usize, end: usize) -> Vec<String> {
        let (ch, toks) = (self.ch, self.toks);
        let mut out = vec![];
        let Some(&t) = toks.get(next) else { return out };
        if !one_space(ch, end, t.s) || !ch[t.s].is_lowercase() {
            return out;
        }
        let w1 = fold_word(&collect(&ch[t.s..t.e]));
        if let Some(&t2) = toks.get(next + 1) {
            if one_space(ch, t.e, t2.s) {
                out.push(format!("{w1} {}", fold_word(&collect(&ch[t2.s..t2.e]))));
            }
        }
        out.push(w1);
        out
    }

    /// Whether a given name standing alone at word `k` (its letters ending at `end`, then `suffix`) is in a person
    /// context. For a name that is also a place (`place`), the cues that also go with a place do not count.
    pub(super) fn person_context(&self, k: usize, end: usize, suffix: Option<Suffix>, place: bool) -> bool {
        let (ch, toks) = (self.ch, self.toks);
        let l = &*LISTS;
        let cue = |p: &String, list: &Words| list.has(p) && !(place && l.place_cues.has(p));
        match suffix {
            Some(Suffix::Contraction(_)) => return true, // Anna'll, Tom'd
            Some(Suffix::Possessive(_)) => {
                let Some(&t) = toks.get(k + 1) else { return false };
                if !one_space(ch, toks[k].e, t.s) {
                    return false;
                }
                let w = fold_word(&collect(&ch[t.s..t.e]));
                return l.possessed.has(&w) || STATE_WORDS.contains(&w.as_str());
            }
            None => {}
        }
        let before = self.phrases_before(k);
        if before.iter().any(|p| cue(p, &l.before)) {
            return true;
        }
        if before.len() >= 2 {
            // "the mother of Anna", "la madre de Ana"
            let w1 = before[0].as_str();
            let w2 = before[1].split(' ').next().unwrap_or("");
            if l.of_words.has(w1) && l.possessed.has(w2) {
                return true;
            }
        }
        self.phrases_after(k + 1, end).iter().any(|p| cue(p, &l.after))
    }
}
