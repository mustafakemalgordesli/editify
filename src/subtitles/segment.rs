//! Groups recognised words into short, readable captions.

use super::{Caption, Word};

const MAX_WORDS: usize = 5;
const MAX_CHARS: usize = 32;
const MAX_DURATION: f64 = 3.0;
/// A pause this long starts a new caption.
const GAP: f64 = 0.6;

fn ends_sentence(w: &str) -> bool {
    w.ends_with(['.', '!', '?', '…'])
}

fn ends_clause(w: &str) -> bool {
    w.ends_with([',', ';', ':'])
}

pub fn group(words: &[Word]) -> Vec<Caption> {
    let mut out: Vec<Caption> = Vec::new();
    let mut cur: Vec<Word> = Vec::new();
    for w in words {
        if let Some(last) = cur.last() {
            let chars = cur
                .iter()
                .map(|w| w.text.chars().count() + 1)
                .sum::<usize>()
                + w.text.chars().count();
            let too_long =
                cur.len() >= MAX_WORDS || chars > MAX_CHARS || w.end - cur[0].start > MAX_DURATION;
            let pause = w.start - last.end > GAP;
            let punct = ends_sentence(&last.text) || (ends_clause(&last.text) && cur.len() >= 2);
            if too_long || pause || punct {
                out.push(Caption {
                    translation: None,
                    words: std::mem::take(&mut cur),
                });
            }
        }
        cur.push(w.clone());
    }
    if !cur.is_empty() {
        out.push(Caption {
            translation: None,
            words: cur,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(spec: &[(&str, f64)]) -> Vec<Word> {
        spec.iter()
            .map(|(t, s)| Word {
                text: t.to_string(),
                start: *s,
                end: *s + 0.3,
            })
            .collect()
    }

    fn texts(c: &[Caption]) -> Vec<String> {
        c.iter().map(Caption::text).collect()
    }

    #[test]
    fn breaks_on_sentences_pauses_and_length() {
        let w = words(&[
            ("Merhaba", 0.0),
            ("arkadaşlar.", 0.4),
            ("Bugün", 0.8),
            ("size", 1.1),
            ("yeni", 1.4),
            ("bir", 1.7),
            ("şey", 2.0),
            ("göstereceğim", 2.3),
            ("sonra", 4.0), // after a long pause
        ]);
        assert_eq!(
            texts(&group(&w)),
            [
                "Merhaba arkadaşlar.",
                "Bugün size yeni bir şey",
                "göstereceğim",
                "sonra"
            ]
        );
    }

    #[test]
    fn long_words_respect_char_limit() {
        let w = words(&[
            ("Çekoslovakyalılaştıramadıklarımızdan", 0.0),
            ("mısınız", 0.3),
        ]);
        assert_eq!(group(&w).len(), 2);
    }

    #[test]
    fn empty_input() {
        assert!(group(&[]).is_empty());
    }
}
