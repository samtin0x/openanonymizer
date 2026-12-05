//! The tagging call of a schema 2 network: a whole text in overlapping windows, one token-probability row per
//! token.
//!
//! 1. The text is tokenized once, with `<s>` and `</s>`, without truncation or padding; the *body* is every token
//!    between them. Offsets are code points.
//! 2. Window `k` covers `body[start_k .. start_k + B]`, where `B` is [`TaggerConfig::window_body`] (254),
//!    `start_0 = 0` and `start_{k+1} = start_k + stride` (192). The windows stop at the first one that reaches the
//!    end of the body, or at [`TaggerConfig::max_windows`] (64): the text is then tagged in part and flagged
//!    incomplete. Each window is `<s>` + its tokens + `</s>`.
//! 3. The windows run in consecutive batches of [`TaggerConfig::batch_windows`] (8), each padded to its longest
//!    window: the batches depend on the text alone, so the int8 network's scores do too.
//! 4. Each body token takes its logits from the window it is most central in (the largest distance to that
//!    window's edges; the earlier window on a tie), and each head's three logits become probabilities by a softmax
//!    of their own.
//! 5. Special tokens, tokens with empty offsets and the lone `▁` token (whose offsets overlap the next token's) are
//!    left out of the result.
//!
//! [`TaggerConfig::window_body`]: crate::config::TaggerConfig::window_body
//! [`TaggerConfig::max_windows`]: crate::config::TaggerConfig::max_windows
//! [`TaggerConfig::batch_windows`]: crate::config::TaggerConfig::batch_windows
use std::ops::Range;

/// The token the tokenizer writes for a lone word-start marker; its offsets overlap the next token's.
pub const SPACE_TOKEN: &str = "\u{2581}";

/// A text as the tagger read it.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Tagged {
    /// The tokens the decoder reads, in text order.
    pub tokens: Vec<TaggedToken>,
    /// The windows the network ran on.
    pub windows: usize,
    /// False when the text needed more windows than the tagger runs: then only the tokens of the first windows
    /// are tagged.
    pub complete: bool,
}

/// One token of a tagged text.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TaggedToken {
    /// The token id.
    pub id: u32,
    /// Start offset in the text (code points, inclusive).
    pub start: usize,
    /// End offset in the text (code points, exclusive).
    pub end: usize,
    /// Per head, in the order of the configuration's heads: the probabilities of `O`, `B` and `I`.
    pub probs: Vec<[f32; 3]>,
}

/// The windows over a body of `len` tokens: slices of at most `body` tokens, `stride` apart, up to the first that
/// reaches the end, at most `max` of them; and whether they reach the end.
pub(crate) fn plan(len: usize, body: usize, stride: usize, max: usize) -> (Vec<Range<usize>>, bool) {
    let mut windows = vec![];
    if len == 0 {
        return (windows, true);
    }
    let mut start = 0;
    loop {
        let end = (start + body).min(len);
        windows.push(start..end);
        if end == len {
            return (windows, true);
        }
        if windows.len() == max {
            return (windows, false);
        }
        start += stride;
    }
}

/// For every body token the windows cover, the window it takes its logits from: the one where it is farthest from
/// an edge, the earlier one on a tie.
pub(crate) fn owners(windows: &[Range<usize>]) -> Vec<usize> {
    let covered = windows.iter().map(|w| w.end).max().unwrap_or(0);
    let mut best: Vec<Option<(usize, usize)>> = vec![None; covered];
    for (k, w) in windows.iter().enumerate() {
        for (i, slot) in best.iter_mut().enumerate().take(w.end).skip(w.start) {
            let centrality = (i - w.start).min(w.end - 1 - i);
            if slot.is_none_or(|(_, c)| centrality > c) {
                *slot = Some((k, centrality));
            }
        }
    }
    best.into_iter().map(|b| b.map_or(0, |(k, _)| k)).collect()
}

/// The softmax of three logits, in single precision.
pub(crate) fn softmax3(l: [f32; 3]) -> [f32; 3] {
    let top = l[0].max(l[1]).max(l[2]);
    let e = l.map(|x| (x - top).exp());
    let sum = e[0] + e[1] + e[2];
    e.map(|x| x / sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_bodies_take_one_window() {
        assert_eq!(plan(0, 254, 192, 64), (vec![], true));
        let one = |len| {
            let (w, complete) = plan(len, 254, 192, 64);
            (w.len(), w[0].clone(), complete)
        };
        assert_eq!(one(1), (1, 0..1, true));
        assert_eq!(one(254), (1, 0..254, true));
    }

    #[test]
    fn windows_are_a_stride_apart_and_stop_at_the_end() {
        assert_eq!(plan(255, 254, 192, 64), (vec![0..254, 192..255], true));
        assert_eq!(plan(446, 254, 192, 64), (vec![0..254, 192..446], true));
        assert_eq!(plan(447, 254, 192, 64), (vec![0..254, 192..446, 384..447], true));
    }

    #[test]
    fn a_body_beyond_the_window_cap_is_tagged_in_part() {
        let (w, complete) = plan(1000, 254, 192, 2);
        assert_eq!(w, vec![0..254, 192..446]);
        assert!(!complete);
        let (w, complete) = plan(446, 254, 192, 2);
        assert_eq!(w.len(), 2);
        assert!(complete, "the second window reaches the end");
    }

    #[test]
    fn each_token_takes_its_most_central_window() {
        let windows = [0..254, 192..446];
        let o = owners(&windows);
        assert_eq!(o.len(), 446);
        assert!(o[..192].iter().all(|&k| k == 0));
        // in the overlap 192..254, distance to window 0's edge is 253 - i and to window 1's i - 192
        assert_eq!((o[192], o[222], o[223], o[253]), (0, 0, 1, 1));
        assert!(o[254..].iter().all(|&k| k == 1));
    }

    #[test]
    fn a_centrality_tie_goes_to_the_earlier_window() {
        // token 3 is 1 from window 0's end edge (0..5) and 1 from window 1's start edge (2..7)
        let o = owners(&[0..5, 2..7]);
        assert_eq!(o[3], 0);
        assert_eq!(o[4], 1);
    }

    #[test]
    fn the_softmax_is_per_head_and_stable() {
        let p = softmax3([0.0, 0.0, 0.0]);
        assert!(p.iter().all(|x| (x - 1.0 / 3.0).abs() < 1e-7));
        let p = softmax3([1000.0, -1000.0, 0.0]);
        assert!((p[0] - 1.0).abs() < 1e-7 && p[1] == 0.0);
        let p = softmax3([0.5, 2.0, -1.0]);
        let e = [0.5f64.exp(), 2.0f64.exp(), (-1.0f64).exp()];
        let s: f64 = e.iter().sum();
        for k in 0..3 {
            assert!((f64::from(p[k]) - e[k] / s).abs() < 1e-6);
        }
    }
}
