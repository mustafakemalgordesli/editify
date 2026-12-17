//! Script alignment: the subtitles show the exact words of a script, on the
//! timing speech recognition found. Recognised words and script words are
//! lined up (Needleman–Wunsch on normalised words, so small spelling
//! differences still match); script words with no partner get times spread
//! between their neighbours.

use super::{Caption, CaptionJob, Word, segment};
use crate::project::Project;

/// One line of the script. In line mode each line becomes one subtitle,
/// with its translation as the second-language line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptLine {
    pub text: String,
    pub translation: Option<String>,
}

/// What [`Project::align_script`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AlignReport {
    /// Subtitles made.
    pub captions: usize,
    /// Script words placed.
    pub words: usize,
    /// Script words that matched a recognised word (same or nearly the same).
    pub matched: usize,
    /// Recognised words the alignment used.
    pub heard: usize,
}

/// Which item a recognised word belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// A clip, by index.
    Clip(usize),
    /// A speech take, by index.
    Take(usize),
}

/// Lowercase letters and digits only, Turkish letters folded to ASCII, so
/// "Dünya," and "dunya" compare equal.
pub fn normalize(word: &str) -> String {
    word.chars()
        .flat_map(char::to_lowercase)
        .filter_map(|c| {
            Some(match c {
                'ç' => 'c',
                'ğ' => 'g',
                'ı' | 'i' | 'î' | 'ì' | 'í' => 'i',
                'ö' | 'ô' | 'ò' | 'ó' => 'o',
                'ş' => 's',
                'ü' | 'û' | 'ù' | 'ú' => 'u',
                'â' | 'à' | 'á' | 'ä' => 'a',
                'é' | 'è' | 'ê' | 'ë' => 'e',
                '\u{307}' => return None, // the dot left by lowercasing İ
                c if c.is_alphanumeric() => c,
                _ => return None,
            })
        })
        .collect()
}

/// 0..1: how alike two normalised words are (1 - edit distance / length).
fn similarity(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let longest = a.len().max(b.len());
    if longest == 0 {
        return 1.0;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + (ca != cb) as usize)
                .min(prev[j + 1] + 1)
                .min(cur[j] + 1);
        }
        prev = cur;
    }
    1.0 - prev[b.len()] as f32 / longest as f32
}

/// Words this alike count as the same word.
const SAME: f32 = 0.7;

/// For each script word, the index of the recognised word it lines up with
/// (also when they differ: a misheard word still gives the timing).
pub fn align(heard: &[String], script: &[String]) -> Vec<Option<usize>> {
    let (n, m) = (script.len(), heard.len());
    const GAP: i32 = -2;
    let score = |i: usize, j: usize| -> i32 {
        let s = similarity(&script[i], &heard[j]);
        if s >= 1.0 {
            4
        } else if s >= SAME {
            2
        } else {
            -3
        }
    };
    // Direction of the best step into each cell: 0 diagonal, 1 up, 2 left.
    let mut dir = vec![0u8; (n + 1) * (m + 1)];
    let mut prev: Vec<i32> = (0..=m as i32).map(|j| j * GAP).collect();
    dir[1..=m].fill(2);
    for i in 1..=n {
        let mut cur = vec![0i32; m + 1];
        cur[0] = i as i32 * GAP;
        dir[i * (m + 1)] = 1;
        for j in 1..=m {
            let diag = prev[j - 1] + score(i - 1, j - 1);
            let up = prev[j] + GAP;
            let left = cur[j - 1] + GAP;
            let (best, d) = if diag >= up && diag >= left {
                (diag, 0)
            } else if up >= left {
                (up, 1)
            } else {
                (left, 2)
            };
            cur[j] = best;
            dir[i * (m + 1) + j] = d;
        }
        prev = cur;
    }
    let mut out = vec![None; n];
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        match dir[i * (m + 1) + j] {
            0 if i > 0 && j > 0 => {
                out[i - 1] = Some(j - 1);
                i -= 1;
                j -= 1;
            }
            1 if i > 0 => i -= 1,
            _ if j > 0 => j -= 1,
            _ => i -= 1,
        }
    }
    out
}

/// Seconds a script word with no partner takes when there is nothing to
/// spread it between.
const LONE_WORD: f64 = 0.3;
/// Shortest time given to an unmatched word squeezed between two others.
const MIN_WORD: f64 = 0.12;

/// Times for every script word: matched words take their partner's time,
/// the rest are spread between their neighbours by length. `weights` is
/// each word's length. Errors if nothing matched at all.
pub fn place(
    heard: &[(f64, f64)],
    matches: &[Option<usize>],
    weights: &[usize],
) -> Option<Vec<(f64, f64)>> {
    let n = matches.len();
    let mut times: Vec<Option<(f64, f64)>> = matches.iter().map(|m| m.map(|j| heard[j])).collect();
    if times.iter().all(Option::is_none) {
        return None;
    }
    // Spreads words lo..hi (exclusive) evenly by weight over [a, b].
    let spread = |times: &mut Vec<Option<(f64, f64)>>, lo: usize, hi: usize, a: f64, b: f64| {
        let total: usize = weights[lo..hi].iter().map(|w| (*w).max(1)).sum();
        let mut t = a;
        for k in lo..hi {
            let len = (b - a).max(0.0) * weights[k].max(1) as f64 / total.max(1) as f64;
            times[k] = Some((t, t + len));
            t += len;
        }
    };
    let mut k = 0;
    while k < n {
        if times[k].is_some() {
            k += 1;
            continue;
        }
        let start = k;
        while k < n && times[k].is_none() {
            k += 1;
        }
        let run = (k - start) as f64;
        match (start.checked_sub(1), (k < n).then_some(k)) {
            (Some(p), Some(q)) => {
                let (pe, qs) = (times[p].unwrap().1, times[q].unwrap().0);
                if qs - pe >= MIN_WORD * run {
                    spread(&mut times, start, k, pe, qs);
                } else {
                    // No room between them: share the neighbours' time too.
                    let (ps, qe) = (times[p].unwrap().0, times[q].unwrap().1);
                    spread(&mut times, p, q + 1, ps, qe.max(ps));
                }
            }
            (None, Some(q)) => {
                let qs = times[q].unwrap().0;
                spread(&mut times, start, k, (qs - LONE_WORD * run).max(0.0), qs);
            }
            (Some(p), None) => {
                let pe = times[p].unwrap().1;
                spread(&mut times, start, k, pe, pe + LONE_WORD * run);
            }
            (None, None) => unreachable!("something matched"),
        }
    }
    Some(times.into_iter().map(Option::unwrap).collect())
}

/// A recognised word in timeline time.
struct Heard {
    owner: Owner,
    text: String,
    start: f64,
    end: f64,
}

impl Project {
    /// Recognised words of every clip and speech take (or only `only`), in
    /// timeline time and order. Trimmed-away and reversed parts are left out.
    fn heard_words(&self, only: Option<Owner>) -> Vec<Heard> {
        let mut out = Vec::new();
        let mut start = 0.0;
        for (i, c) in self.clips.iter().enumerate() {
            let len = c.timeline_len();
            if !c.reversed && only.is_none_or(|o| o == Owner::Clip(i)) {
                for w in c.captions.iter().flat_map(|cap| &cap.words) {
                    let (s, e) = (w.start.max(c.in_s), w.end.min(c.out_s));
                    if e > s || (w.start >= c.in_s && w.start < c.out_s) {
                        out.push(Heard {
                            owner: Owner::Clip(i),
                            text: normalize(&w.text),
                            start: start + c.tau_at(s),
                            end: start + c.tau_at(e.max(s)),
                        });
                    }
                }
            }
            start += len;
        }
        for (i, v) in self.voiceovers.iter().enumerate() {
            if only.is_some_and(|o| o != Owner::Take(i)) {
                continue;
            }
            let (a, b) = (v.offset, v.offset + v.duration);
            for w in v.captions.iter().flat_map(|cap| &cap.words) {
                if w.end > a && w.start < b {
                    out.push(Heard {
                        owner: Owner::Take(i),
                        text: normalize(&w.text),
                        start: v.to_timeline(w.start.max(a)),
                        end: v.to_timeline(w.end.min(b)),
                    });
                }
            }
        }
        out.retain(|h| !h.text.is_empty());
        out.sort_by(|x, y| x.start.total_cmp(&y.start));
        out
    }

    /// Timeline time `t` in `owner`'s source time.
    fn source_time(&self, owner: Owner, t: f64) -> f64 {
        match owner {
            Owner::Clip(i) => {
                let c = &self.clips[i];
                let local = (t - self.clip_start(i)).clamp(0.0, c.timeline_len());
                c.src_at(local)
            }
            Owner::Take(i) => {
                let v = &self.voiceovers[i];
                v.file_at(t).clamp(v.offset, v.offset + v.duration)
            }
        }
    }

    /// Replaces the subtitles with the script's words, timed by the
    /// recognised words already there (run speech recognition first).
    /// `per_line`: each script line is one subtitle (with its translation);
    /// otherwise the words are grouped into subtitles automatically.
    /// `only` limits it to one clip or speech take. Undoable.
    pub fn align_script(
        &mut self,
        lines: &[ScriptLine],
        per_line: bool,
        only: Option<Owner>,
    ) -> Result<AlignReport, String> {
        let heard = self.heard_words(only);
        if heard.is_empty() {
            return Err(
                "there are no recognised words to time the script by; run generate_captions first"
                    .into(),
            );
        }
        // Script words, with the line each comes from. Pure punctuation
        // ("—") is kept with the word before it.
        let mut words: Vec<(String, usize)> = Vec::new();
        for (li, line) in lines.iter().enumerate() {
            for token in line.text.split_whitespace() {
                match words.last_mut() {
                    Some((prev, pl)) if normalize(token).is_empty() && *pl == li => {
                        prev.push(' ');
                        prev.push_str(token);
                    }
                    _ => words.push((token.to_string(), li)),
                }
            }
        }
        if words.is_empty() {
            return Err("the script is empty".into());
        }
        let script_norm: Vec<String> = words.iter().map(|(w, _)| normalize(w)).collect();
        let heard_norm: Vec<String> = heard.iter().map(|h| h.text.clone()).collect();
        let matches = align(&heard_norm, &script_norm);
        let matched = matches
            .iter()
            .zip(&script_norm)
            .filter(|(m, s)| m.is_some_and(|j| similarity(s, &heard_norm[j]) >= SAME))
            .count();
        if matched == 0 {
            return Err("none of the script's words were heard; is it the right script?".into());
        }
        let weights: Vec<usize> = script_norm.iter().map(|s| s.chars().count()).collect();
        let spans: Vec<(f64, f64)> = heard.iter().map(|h| (h.start, h.end)).collect();
        let times = place(&spans, &matches, &weights).expect("something matched");
        // Each word belongs to the item its partner (or the nearest matched
        // word before it, else after it) belongs to.
        let mut owners: Vec<Option<Owner>> =
            matches.iter().map(|m| m.map(|j| heard[j].owner)).collect();
        let mut last = None;
        for o in owners.iter_mut() {
            match o {
                Some(x) => last = Some(*x),
                None => *o = last,
            }
        }
        let mut next = None;
        for o in owners.iter_mut().rev() {
            match o {
                Some(x) => next = Some(*x),
                None => *o = next,
            }
        }
        let owners: Vec<Owner> = owners.into_iter().map(Option::unwrap).collect();

        // Runs of words with the same owner (and, per line, the same line).
        let mut runs: Vec<(Owner, Option<usize>, Vec<Word>)> = Vec::new();
        for (k, (text, li)) in words.iter().enumerate() {
            let owner = owners[k];
            let line = per_line.then_some(*li);
            let (s, e) = times[k];
            let word = Word {
                text: text.clone(),
                start: self.source_time(owner, s),
                end: self.source_time(owner, e),
            };
            match runs.last_mut() {
                Some((o, l, ws)) if *o == owner && *l == line => ws.push(word),
                _ => runs.push((owner, line, vec![word])),
            }
        }

        // Clear the items that were listened to, then fill them.
        let mut touched: Vec<Owner> = heard.iter().map(|h| h.owner).collect();
        touched.dedup();
        for o in &touched {
            self.captions_mut(*o).clear();
        }
        let mut count = 0;
        for (owner, line, ws) in runs {
            let caps = match line {
                Some(li) => vec![Caption {
                    translation: lines[li]
                        .translation
                        .as_deref()
                        .map(str::trim)
                        .filter(|t| !t.is_empty())
                        .map(String::from),
                    words: ws,
                }],
                None => segment::group(&ws),
            };
            count += caps.len();
            self.captions_mut(owner).extend(caps);
        }
        for o in &touched {
            let caps = self.captions_mut(*o);
            caps.sort_by(|x, y| x.start().total_cmp(&y.start()));
            if let Owner::Clip(i) = o {
                self.clips[*i].caption_job = CaptionJob::Idle;
            }
        }
        self.touch();
        Ok(AlignReport {
            captions: count,
            words: words.len(),
            matched,
            heard: heard.len(),
        })
    }

    fn captions_mut(&mut self, owner: Owner) -> &mut Vec<Caption> {
        match owner {
            Owner::Clip(i) => &mut self.clips[i].captions,
            Owner::Take(i) => &mut self.voiceovers[i].captions,
        }
    }
}

/// Splits a script into lines. A line `English text | Türkçe çeviri` (or
/// with a tab) carries its translation after the separator.
pub fn parse_lines(script: &str) -> Vec<ScriptLine> {
    script
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| match l.split_once('|').or_else(|| l.split_once('\t')) {
            Some((a, b)) => ScriptLine {
                text: a.trim().to_string(),
                translation: Some(b.trim().to_string()).filter(|t| !t.is_empty()),
            },
            None => ScriptLine {
                text: l.to_string(),
                translation: None,
            },
        })
        .filter(|l| !l.text.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(ws: &[&str]) -> Vec<String> {
        ws.iter().map(|w| normalize(w)).collect()
    }

    #[test]
    fn normalizes_case_punctuation_and_turkish_letters() {
        assert_eq!(normalize("Dünya,"), "dunya");
        assert_eq!(normalize("İSTANBUL'a"), "istanbula");
        assert_eq!(normalize("—"), "");
        assert_eq!(normalize("ŞIMDI"), "simdi");
    }

    #[test]
    fn lines_up_misheard_missing_and_extra_words() {
        let heard = n(&["hello", "word", "this", "is", "uh", "editify"]);
        let script = n(&["Hello", "world,", "this", "really", "is", "Editify."]);
        let m = align(&heard, &script);
        assert_eq!(m[0], Some(0));
        assert_eq!(m[1], Some(1), "misheard word keeps its place");
        assert_eq!(m[2], Some(2));
        assert_eq!(m[3], None, "a word Whisper missed");
        assert_eq!(m[4], Some(3));
        assert_eq!(m[5], Some(5), "the filler is skipped");
    }

    #[test]
    fn unmatched_words_get_times_between_neighbours() {
        let heard = [(0.0, 0.5), (1.5, 2.0)];
        let t = place(&heard, &[Some(0), None, Some(1)], &[4, 4, 4]).unwrap();
        assert_eq!(t[0], (0.0, 0.5));
        assert_eq!(t[1], (0.5, 1.5));
        assert_eq!(t[2], (1.5, 2.0));
        // No room: the neighbours share their time.
        let heard = [(0.0, 0.5), (0.5, 1.0)];
        let t = place(&heard, &[Some(0), None, Some(1)], &[1, 1, 1]).unwrap();
        assert!(
            t.windows(2)
                .all(|w| w[0].1 <= w[1].0 + 1e-9 && w[0].0 < w[0].1)
        );
        assert!((t[2].1 - 1.0).abs() < 1e-9);
        // Words before the first and after the last match.
        let t = place(&[(2.0, 2.5)], &[None, Some(0), None], &[1, 1, 1]).unwrap();
        assert!(t[0].1 <= 2.0 && t[2].0 >= 2.5);
        assert!(place(&[(0.0, 1.0)], &[None], &[1]).is_none());
    }

    #[test]
    fn parses_script_lines_with_translations() {
        let l = parse_lines("Hello there | Merhaba\n\n  Plain line  \nTabbed\tSekmeli\n");
        assert_eq!(l.len(), 3);
        assert_eq!(l[0].text, "Hello there");
        assert_eq!(l[0].translation.as_deref(), Some("Merhaba"));
        assert_eq!(l[1].translation, None);
        assert_eq!(l[2].translation.as_deref(), Some("Sekmeli"));
    }

    fn project_with_heard(words: &[(&str, f64, f64)]) -> Project {
        use crate::media::probe::MediaInfo;
        let mut p = Project::default();
        p.add(
            "/tmp/a.mp4".into(),
            MediaInfo {
                duration: 10.0,
                width: 640,
                height: 360,
                fps: 25.0,
                has_audio: true,
                ..MediaInfo::default()
            },
        );
        p.clips[0].captions = segment::group(
            &words
                .iter()
                .map(|(t, s, e)| Word {
                    text: t.to_string(),
                    start: *s,
                    end: *e,
                })
                .collect::<Vec<_>>(),
        );
        p
    }

    #[test]
    fn script_replaces_recognised_text_keeping_timing() {
        let mut p = project_with_heard(&[
            ("hello", 1.0, 1.4),
            ("word", 1.5, 1.9),
            ("this", 3.0, 3.2),
            ("is", 3.3, 3.4),
            ("editor", 3.5, 4.0),
        ]);
        let lines = parse_lines("Hello world. | Merhaba dünya.\nThis is Editify! | Bu Editify!");
        let r = p.align_script(&lines, true, None).unwrap();
        assert_eq!(r.captions, 2);
        assert_eq!(r.words, 5);
        let caps = &p.clips[0].captions;
        assert_eq!(caps[0].text(), "Hello world.");
        assert_eq!(caps[0].translation.as_deref(), Some("Merhaba dünya."));
        assert_eq!((caps[0].start(), caps[0].end()), (1.0, 1.9));
        assert_eq!(caps[1].text(), "This is Editify!");
        assert_eq!((caps[1].start(), caps[1].end()), (3.0, 4.0));
        assert_eq!(caps[1].translation.as_deref(), Some("Bu Editify!"));
        // Without per-line mode the words are grouped automatically.
        let r = p
            .align_script(
                &[ScriptLine {
                    text: "Hello world. This is Editify!".into(),
                    translation: None,
                }],
                false,
                None,
            )
            .unwrap();
        assert_eq!(r.captions, 2);
        assert!(p.clips[0].captions.iter().all(|c| c.translation.is_none()));
    }

    #[test]
    fn needs_recognised_words_and_a_matching_script() {
        let mut p = project_with_heard(&[]);
        assert!(p.align_script(&parse_lines("Hi"), true, None).is_err());
        let mut p = project_with_heard(&[("hello", 1.0, 1.4)]);
        assert!(p.align_script(&parse_lines("zzz qqq"), true, None).is_err());
        assert_eq!(p.clips[0].captions[0].text(), "hello", "nothing changed");
    }
}
