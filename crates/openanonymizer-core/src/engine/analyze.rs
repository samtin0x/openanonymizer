//! The detection pipeline: the finders on the text and its views, the value filters and the overlap resolution.
use super::resolve::resolve;
use super::veto::vetoed;
use super::{Analysis, Redactor};
use crate::cues::Cues;
use crate::detectors::identity::{id_labels, partial, schemes, AFTER_WINDOW, NEG_WINDOW};
use crate::detectors::payment::expiry;
use crate::detectors::{address, company, email, Match, FINDERS, IDENTIFIERS};
use crate::error::Error;
use crate::judge::{self, ner, Detail, Scored};
use crate::text::chars::is_digit;
use crate::text::views::{ascii_digits, noise_view, spoken_view, View};
use crate::text::Text;
use openanonymizer_stdnum::Date;
use std::collections::HashSet;

static NOT_NUMBERS: [&str; 2] = ["EMAIL", "ADDRESS"];

/// A number made of one repeated digit (six or more), e.g. a "000000" placeholder.
fn is_repeated_digit_value(text: &Text, m: &Match) -> bool {
    if NOT_NUMBERS.contains(&m.kind.as_str()) || m.kind.starts_with("ADDRESS") {
        return false;
    }
    let d: Vec<char> = text.slice(m.start, m.end).iter().copied().filter(|&c| is_digit(c)).collect();
    let set: HashSet<char> = d.iter().copied().collect();
    d.len() >= 6 && set.len() == 1
}

/// The name tagger's matches in a text and its entities before the thresholds.
type Named = (Vec<Match>, Vec<ner::Entity>);

/// The text the pipeline reads: `text` with its digits in ASCII, or None when it is too short to hold a value.
fn prepare(text: &str) -> Option<Text> {
    if text.chars().count() < 5 {
        return None;
    }
    Some(crate::observe::stage!("prep", Text::from(ascii_digits(text))))
}

/// A cue other than `NEG` just before or after the match.
fn has_positive_cue_near(cues: &Cues, m: &Match) -> bool {
    for c in [cues.before(m.start, NEG_WINDOW), cues.after(m.end, AFTER_WINDOW)].into_iter().flatten() {
        if &*c.kind != "NEG" {
            return true;
        }
    }
    false
}

/// Whether a finding of the noise view counts: it covers a position the view changed, and if it covers only
/// regrouped digits, it is a card, an IBAN, a company identifier or a labelled value, or has a cue nearby.
fn is_noise_finding_kept(view: &View, cues: &Cues, m: &Match) -> bool {
    let hit: Vec<usize> = (m.start..m.end).filter(|k| view.changed.contains(k)).collect();
    if hit.is_empty() {
        return false;
    }
    !hit.iter().all(|k| view.regroup.contains(k))
        || m.kind.starts_with("CARD")
        || m.kind.starts_with("IBAN")
        || company::is_company_type(&m.kind)
        || m.kind == "ID_UNVERIFIED"
        || has_positive_cue_near(cues, m)
}

impl Redactor {
    /// The identifier finders on `t`, with `cues` (built from `t` when None).
    fn ids(&self, t: &Text, cues: Option<&Cues>, today: Date) -> Vec<Match> {
        let owned;
        let cues = match cues {
            Some(c) => c,
            None => {
                owned = crate::observe::stage!("cues_view", Cues::new(t, today, self.strict()));
                &owned
            }
        };
        let mut found: Vec<Match> = vec![];
        for d in IDENTIFIERS {
            let x = crate::observe::stage!(d.name(), d.find(t, cues, &found));
            crate::observe::count(d.name(), x.len());
            found.extend(x);
        }
        found
    }

    /// The identifier finders on a normalised view, with spans mapped back to the original text.
    fn view_ids(&self, view: &View, today: Date) -> Vec<Match> {
        let mut found = self.ids(&view.text, None, today);
        if view.starts.is_some() {
            for m in &mut found {
                let (a, b) = view.span(m.start, m.end);
                m.start = a;
                m.end = b;
            }
        }
        found
    }

    /// Find the personal data in `text`: non-overlapping matches sorted by start, with code-point offsets into
    /// `text`.
    ///
    /// ```
    /// use openanonymizer_core::{Reason, Redactor};
    ///
    /// let ms = Redactor::new().analyze("Mi DNI es 12345678Z")?.matches;
    /// assert_eq!((ms[0].start, ms[0].end, ms[0].kind.as_str()), (10, 19, "ES_DNI"));
    /// assert_eq!(ms[0].reason, Reason::Checksum);
    /// # Ok::<(), openanonymizer_core::Error>(())
    /// ```
    ///
    /// # Errors
    /// [`Error::InputTooLarge`] when `text` is longer than
    /// [`max_input_bytes`](crate::RedactorBuilder::max_input_bytes); [`Error::Incomplete`] when the scan stopped
    /// early and the redactor's policy is [`LimitPolicy::Refuse`](crate::LimitPolicy::Refuse);
    /// [`Error::NoClock`] on a target without a clock when no date was given.
    /// [`Error::Judge`] in Full mode when the judge model fails to load or to score.
    pub fn analyze(&self, text: &str) -> Result<Analysis, Error> {
        self.analyze_detail(text).map(|(analysis, _)| analysis)
    }

    /// [`analyze`](Redactor::analyze), plus every candidate the judge scored with its probability (none in Fast
    /// mode): for the golden gate of Full mode.
    ///
    /// # Errors
    /// As [`analyze`](Redactor::analyze).
    #[doc(hidden)]
    pub fn analyze_scored(&self, text: &str) -> Result<(Analysis, Vec<Scored>), Error> {
        self.analyze_detail(text).map(|(analysis, detail)| (analysis, detail.judged))
    }

    /// [`analyze`](Redactor::analyze), plus what the models scored: the judge's candidates and the name tagger's
    /// entities before the thresholds (none in Fast mode). For the golden and parity checks of Full mode.
    ///
    /// # Errors
    /// As [`analyze`](Redactor::analyze).
    #[doc(hidden)]
    pub fn analyze_detail(&self, text: &str) -> Result<(Analysis, Detail), Error> {
        self.check_size(text.len())?;
        let (matches, detail, complete) = self.scan_detail(text, self.today_now()?.ymd())?;
        Ok((self.settle(text, matches, complete)?, detail))
    }

    /// The detection pipeline on `text` as one bounded scan ([`crate::engine::limits`]): the matches, and whether every
    /// rule finished.
    pub(super) fn scan(&self, text: &str, today: Date) -> Result<(Vec<Match>, bool), Error> {
        self.scan_detail(text, today).map(|(matches, _, complete)| (matches, complete))
    }

    /// [`scan`](Redactor::scan), with what the models scored. The scan is incomplete only when a rule stopped
    /// early: past the name tagger's window cap a long text keeps its rule and judge matches, as without a tagger
    /// (counted as `ner_incomplete`).
    fn scan_detail(&self, text: &str, today: Date) -> Result<(Vec<Match>, Detail, bool), Error> {
        let (found, outcome) = crate::engine::limits::scan(|| self.detect(text, today));
        crate::observe::count("backtrack_runs", outcome.runs);
        if !outcome.complete {
            crate::observe::count("incomplete", 1);
        }
        let (matches, detail) = found?;
        Ok((matches, detail, outcome.complete))
    }

    /// The rules, then in Full mode the judge and the name tagger, on `text`; their matches join the
    /// rule matches through the overlap resolution. It keeps every rule match, except a rule name inside a longer
    /// name of the same type from the tagger (no judge candidate overlaps a rule match).
    fn detect(&self, text: &str, today: Date) -> Result<(Vec<Match>, Detail), Error> {
        let Some(t) = prepare(text) else { return Ok((vec![], Detail::default())) };
        let found = self.rules(&t, today);
        let Some((scorer, threshold)) = self.active_judge() else { return Ok((found, Detail::default())) };
        let (extra, judged) = crate::observe::stage!("judge", judge::judge(&t, &found, scorer, threshold))?;
        crate::observe::count("judge_candidates", judged.len());
        crate::observe::count("judge", extra.len());
        #[cfg_attr(target_arch = "wasm32", allow(clippy::needless_update, reason = "the other builds' entities"))]
        let mut detail = Detail { judged, ..Detail::default() };
        let mut all = found;
        let mut added = !extra.is_empty();
        all.extend(extra);
        if let Some((matches, entities)) = self.tag_names(&t, &all)? {
            added |= !matches.is_empty();
            all.extend(matches);
            detail.set_entities(entities);
        }
        Ok((if added { resolve(all) } else { all }, detail))
    }

    /// The name tagger's matches in `t` beside the rule and judge matches `taken` and its entities before the
    /// thresholds; None when the mode does not run it.
    #[cfg(not(target_arch = "wasm32"))]
    fn tag_names(&self, t: &Text, taken: &[Match]) -> Result<Option<Named>, Error> {
        let Some((tagger, settings)) = self.active_tagger()? else { return Ok(None) };
        let found = crate::observe::stage!("ner", ner::filters::find(t, taken, tagger, settings))?;
        if !found.complete {
            crate::observe::count("ner_incomplete", 1);
        }
        Ok(Some((found.matches, found.entities)))
    }

    /// The WebAssembly build has no name tagger.
    #[cfg(target_arch = "wasm32")]
    #[allow(clippy::unnecessary_wraps, clippy::unused_self, reason = "the signature of the other builds")]
    fn tag_names(&self, _t: &Text, _taken: &[Match]) -> Result<Option<Named>, Error> {
        Ok(None)
    }

    /// The rule pipeline on `text`, without the input checks of [`analyze`](Redactor::analyze) and without the
    /// judge.
    pub(super) fn find(&self, text: &str, today: Date) -> Vec<Match> {
        prepare(text).map_or_else(Vec::new, |t| self.rules(&t, today))
    }

    /// The rule pipeline on the prepared text.
    fn rules(&self, t: &Text, today: Date) -> Vec<Match> {
        let mut found = crate::observe::stage!("emails", email::emails(t));
        crate::observe::count("emails", found.len());
        let cues = crate::observe::stage!("cues", Cues::new(t, today, self.strict()).with_categories(self.categories));
        crate::observe::count("cue_items", cues.items.len());
        self.find_in_text(t, &cues, today, &mut found);
        self.find_in_views(t, &cues, today, &mut found);
        for f in FINDERS {
            let x = crate::observe::stage!(f.name(), f.find(t, &cues, &found));
            crate::observe::count(f.name(), x.len());
            found.extend(x.into_iter().filter(|m| !vetoed(t, m)));
        }
        Self::resolve_and_complete(t, &cues, found)
    }

    /// The address, identifier and partial-value finders on the text itself.
    fn find_in_text(&self, t: &Text, cues: &Cues, today: Date, found: &mut Vec<Match>) {
        if self.addresses {
            let x = crate::observe::stage!("addresses", address::find_folded(t, &cues.folded));
            crate::observe::count("addresses", x.len());
            found.extend(x);
        }
        let x = crate::observe::stage!("ids", self.ids(t, Some(cues), today));
        found.extend(x);
        if self.partials {
            let x = crate::observe::stage!("partials", partial::partials(t, cues));
            crate::observe::count("partials", x.len());
            found.extend(x);
            let x = crate::observe::stage!("labelled_partials", partial::labelled_partials(t, cues, found));
            crate::observe::count("labelled_partials", x.len());
            found.extend(x);
        }
    }

    /// The identifier finders on the spoken and noise views. A finding of the noise view counts only where the
    /// view changed the text, and one it owes only to regrouped digits needs a strong type or a cue.
    fn find_in_views(&self, t: &Text, cues: &Cues, today: Date, found: &mut Vec<Match>) {
        if self.spoken {
            if let Some(sv) = crate::observe::stage!("spoken_view", spoken_view(t)) {
                let x = crate::observe::stage!("ids_spoken", self.view_ids(&sv, today));
                found.extend(x);
            }
        }
        if let Some(nv) = crate::observe::stage!("noise_view", noise_view(t)) {
            let x = crate::observe::stage!("ids_noise", self.view_ids(&nv, today));
            found.extend(x.into_iter().filter(|m| is_noise_finding_kept(&nv, cues, m)));
        }
    }

    /// Overlap resolution, then the document labels and card expiry dates, which read the resolved findings.
    fn resolve_and_complete(t: &Text, cues: &Cues, found: Vec<Match>) -> Vec<Match> {
        crate::observe::count("resolve_in", found.len());
        let mut found: Vec<Match> = crate::observe::stage!(
            "resolve",
            resolve(found).into_iter().filter(|m| !is_repeated_digit_value(t, m)).collect()
        );
        crate::observe::stage!("scheme_labels", schemes::label_types(t, cues, &mut found));
        let labels = crate::observe::stage!("id_labels", id_labels::label_ids(t, &cues.folded, &found));
        crate::observe::count("id_labels", labels.len());
        if !labels.is_empty() {
            found.extend(labels);
            found.sort_by_key(|m| m.start);
        }
        let dates = crate::observe::stage!("card_expiry", expiry::card_expiry(t, &cues.folded, &found));
        crate::observe::count("card_expiry", dates.len());
        if !dates.is_empty() {
            found.extend(dates);
            found = resolve(found);
        }
        found
    }

    /// [`analyze`](Redactor::analyze) plus a [`Stats`](crate::observe::Stats) record of this call: time and calls per
    /// pipeline stage, candidate counts and matches per type. Collection is on for this call only, on the calling
    /// thread; the matches are the same as `analyze` returns.
    ///
    /// ```
    /// use openanonymizer_core::Redactor;
    ///
    /// let (found, st) = Redactor::new().analyze_with_stats("Mi DNI es 12345678Z")?;
    /// assert_eq!(st.matches["ES_DNI"], 1);
    /// assert_eq!(st.counts["resolve_out"], found.matches.len() as u64);
    /// assert!(st.stages["cues"].calls >= 1);
    /// # Ok::<(), openanonymizer_core::Error>(())
    /// ```
    ///
    /// # Errors
    /// As [`analyze`](Redactor::analyze).
    pub fn analyze_with_stats(&self, text: &str) -> Result<(Analysis, crate::observe::Stats), Error> {
        let (found, mut st) = crate::observe::collect(|| self.analyze(text));
        let found = found?;
        for m in &found.matches {
            *st.matches.entry(m.kind.clone()).or_default() += 1;
        }
        st.counts.insert("resolve_out", found.matches.len() as u64);
        Ok((found, st))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::Reason;

    const TODAY: Date = (2026, 1, 15);

    #[test]
    fn a_repeated_digit_is_not_a_value() {
        let t = Text::new("id 111111111 and 1111-1111 and 11111 and 111111112");
        let at =
            |a: usize, b: usize, kind: &str| is_repeated_digit_value(&t, &Match::new(a, b, kind, "", Reason::Context));
        assert!(at(3, 12, "NATIONAL_ID"));
        assert!(at(17, 26, "NATIONAL_ID"), "separators are ignored");
        assert!(!at(31, 36, "NATIONAL_ID"), "fewer than six digits");
        assert!(!at(41, 50, "NATIONAL_ID"), "two distinct digits");
        assert!(!at(3, 12, "EMAIL"), "e-mail addresses are exempt");
        assert!(!at(3, 12, "ADDRESS_STREET"), "addresses are exempt");
    }

    #[test]
    fn the_category_finders_run_with_their_vetoes() {
        let r = Redactor::new();
        let kinds = |s: &str| r.find(s, TODAY).into_iter().map(|m| (m.kind, m.value)).collect::<Vec<_>>();
        assert_eq!(
            kinds("IMEI 493861257042134, user: marta_k92"),
            [("IMEI".to_owned(), "493861257042134".to_owned()), ("USERNAME".to_owned(), "marta_k92".to_owned())]
        );
        assert_eq!(kinds("say hi on @ilse_v please").len(), 1);
        assert!(kinds("say hi on @Instagram please").is_empty(), "a platform name is not a username");
        assert_eq!(kinds("reported by anna_berg today").len(), 1);
        assert!(kinds("reported by post_type: public").is_empty(), "a field key is not a username");
    }

    #[test]
    fn digits_only_the_noise_view_regrouped_need_a_label_unless_a_card_or_iban() {
        let (p, _) = plain_and_strict();
        // found on the noise view alone, where the only changes are the separators between the digits
        assert_eq!(
            kinds(&p, "pay with 5-5-0000 55.55555559 today"),
            [(9, 29, "CARD".to_owned(), Reason::Checksum)],
            "cards are exempt"
        );
        assert!(kinds(&p, "pay with 4821-30-67 F today").is_empty(), "an ID without a label");
        assert_eq!(kinds(&p, "DNI 4821-30-67 F today"), [(4, 16, "ES_DNI".to_owned(), Reason::Checksum)]);
    }

    // ---- the strict rule switches -------------------------------------------------------------------------------

    fn kinds(r: &Redactor, text: &str) -> Vec<(usize, usize, String, Reason)> {
        r.find(text, TODAY).into_iter().map(|m| (m.start, m.end, m.kind, m.reason)).collect()
    }

    fn plain_and_strict() -> (Redactor, Redactor) {
        let p = crate::engine::tests::redactor();
        let s = p.to_builder().strict(true).build();
        (p, s)
    }

    #[test]
    fn strict_switches_take_a_checksum_pass_without_a_label() {
        let (p, s) = plain_and_strict();
        for (text, a, b, kind) in
            [("the value 123456782 was printed", 10, 19, "NL_BSN"), ("AB123456C on file", 0, 9, "UK_NINO")]
        {
            assert!(kinds(&p, text).is_empty(), "{text:?}");
            assert_eq!(kinds(&s, text), [(a, b, kind.to_owned(), Reason::Checksum)], "{text:?}");
        }
        // values that already pass without the switches are unchanged
        let labelled = "codes 811228-9874 and more";
        assert_eq!(kinds(&s, labelled), kinds(&p, labelled));
    }

    #[test]
    fn strict_switches_reach_the_spoken_and_noise_views() {
        let (p, s) = plain_and_strict();
        let spoken = "the value one two three four five six seven eight two was printed";
        assert!(kinds(&p, spoken).is_empty());
        assert_eq!(kinds(&s, spoken), [(10, 53, "NL_BSN".to_owned(), Reason::Checksum)]);
        let hidden = "the value 1234\u{200b}56782 was printed";
        assert!(kinds(&p, hidden).is_empty());
        assert_eq!(kinds(&s, hidden), [(10, 20, "NL_BSN".to_owned(), Reason::Checksum)]);
        // digits that the noise view only regrouped still need a label, with the switches too; unlabelled, the strict
        // phone finder reads them as a valid national number
        let regrouped = "the value 1234 567 82 was printed";
        assert!(kinds(&p, regrouped).is_empty());
        assert_eq!(kinds(&s, regrouped), [(10, 21, "PHONE".to_owned(), Reason::Pattern)]);
        assert_eq!(kinds(&s, "BSN 1234 567 82 was printed"), [(4, 15, "NL_BSN".to_owned(), Reason::Checksum)]);
    }

    #[test]
    fn strict_switches_take_an_unlabelled_high_entropy_secret() {
        let (p, s) = plain_and_strict();
        let text = "see Zq8rT2mWx9LkP4vNb7Hc3Jd6Fg1Ks5Ly0Qa8Xw here";
        assert!(kinds(&p, text).is_empty());
        assert_eq!(kinds(&s, text), [(4, 42, "SECRET".to_owned(), Reason::Context)]);
    }
}
