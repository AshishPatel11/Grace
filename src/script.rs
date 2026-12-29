//! Scripts whose letters change their form next to each other: Hindi, Bengali, Tamil, Thai, Burmese,
//! Khmer and their neighbours.
//!
//! A terminal has one place for each letter. Drawn one by one, a vowel sign like "ि" stands alone, on a
//! dotted circle, and joined letters like "क्ष" fall apart. So a word of these scripts is drawn in one
//! piece, from the place of its first letter. A real word is mostly narrower than its places; one that is
//! wider is pressed together a little, so that it never runs into the next word.

/// Is it part of such a word? (The danda "।" at the end of a sentence too.)
pub fn joins(c: char) -> bool {
    matches!(c as u32,
        0x0900..=0x109F     // from Devanagari (Hindi) over Tamil, Sinhala, Thai and Tibetan to Burmese
        | 0x1780..=0x17FF   // Khmer
        | 0x1A20..=0x1AAF   // Tai Tham
        | 0x1CD0..=0x1CFF   // signs for Vedic texts
        | 0xA8E0..=0xA8FF   // more Devanagari
        | 0xA9E0..=0xA9FF   // more Burmese
        | 0xAA60..=0xAA7F
    )
}

/// These letters look small next to the terminal's own: they are drawn this much bigger.
pub const SIZE: f32 = 1.1;

/// How much a word `wide` pixels wide is pressed together to fit in `places` places of `cell` pixels.
/// It may use a part of the empty place behind it (`free`).
pub fn squeeze(wide: f32, places: usize, cell: f32, free: bool) -> f32 {
    let room = (places as f32 + if free { 0.4 } else { 0.0 }) * cell;
    (room / wide.max(1.0)).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_words_join_and_others_do_not() {
        for w in ["हाँ", "क्यों", "चिंता", "है।", "বাংলা", "தமிழ்", "ไทย", "မြန်မာ", "ខ្មែរ", "१२३"] {
            assert!(w.chars().all(joins), "{w}");
        }
        for c in "aé ,.│❯✅中한あא1".chars() {
            assert!(!joins(c), "{c}");
        }
    }

    #[test]
    fn a_word_never_runs_into_the_next() {
        assert_eq!(squeeze(20.0, 3, 9.0, false), 1.0);
        assert_eq!(squeeze(36.0, 3, 9.0, false), 0.75);
        assert_eq!(squeeze(30.0, 3, 9.0, true), 1.0);
        assert!(squeeze(36.0, 3, 9.0, true) * 36.0 <= 3.4 * 9.0 + 0.01);
    }
}
