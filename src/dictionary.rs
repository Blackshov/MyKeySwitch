//! Local frequency dictionaries used for layout correction and typo checks.
//!
//! Data: FrequencyWords by Hermit Dave. Repository code is MIT; frequency
//! content is CC BY-SA 4.0 (OpenSubtitles 2018 via OPUS). See
//! `assets/dict/FrequencyWords-LICENSE.txt` and `assets/dict/NOTICE.md`. Only
//! aggregated word frequencies are embedded; no user text is sent anywhere.

use std::sync::OnceLock;

use crate::keymap::Lang;

const EN_DATA: &str = include_str!("../assets/dict/en_50k.txt");
const RU_DATA: &str = include_str!("../assets/dict/ru_50k.txt");

#[derive(Debug, Clone)]
pub struct Entry {
    pub word: String,
    pub frequency: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Dictionary {
    entries: Vec<Entry>,
}

impl Dictionary {
    pub fn from_text(text: &str) -> Self {
        let mut entries = Vec::new();
        for line in text.lines() {
            let mut parts = line.split_whitespace();
            let Some(word) = parts.next() else {
                continue;
            };
            let Some(frequency) = parts.next().and_then(|value| value.parse::<u64>().ok()) else {
                continue;
            };
            let word = normalize(word);
            if !is_valid_word(&word) || frequency == 0 {
                continue;
            }
            entries.push(Entry { word, frequency });
        }
        entries.sort_by(|a, b| a.word.cmp(&b.word));
        entries.dedup_by(|a, b| a.word == b.word);
        Self { entries }
    }

    pub fn frequency(&self, word: &str) -> u64 {
        let normalized = normalize(word);
        let index = self
            .entries
            .binary_search_by(|entry| entry.word.as_str().cmp(normalized.as_str()));
        match index {
            Ok(index) => self.entries[index].frequency,
            Err(_) => 0,
        }
    }

    pub fn contains(&self, word: &str) -> bool {
        self.frequency(word) > 0
    }

    pub fn has_prefix(&self, prefix: &str) -> bool {
        let normalized = normalize(prefix);
        if normalized.is_empty() {
            return true;
        }
        let index = self
            .entries
            .partition_point(|entry| entry.word.as_str() < normalized.as_str());
        index < self.entries.len() && self.entries[index].word.starts_with(&normalized)
    }

    pub fn best_prefix_frequency(&self, prefix: &str) -> u64 {
        let normalized = normalize(prefix);
        if normalized.is_empty() {
            return u64::MAX;
        }
        let start = self
            .entries
            .partition_point(|entry| entry.word.as_str() < normalized.as_str());
        self.entries[start..]
            .iter()
            .take_while(|entry| entry.word.starts_with(&normalized))
            .map(|entry| entry.frequency)
            .max()
            .unwrap_or(0)
    }

    /// Best word within Damerau-Levenshtein distance one in the alphabet of
    /// `lang` that occurs at least `min_frequency` times. Used for typo
    /// correction of unknown Russian and English words.
    pub fn nearest(&self, word: &str, lang: Lang, min_frequency: u64) -> Option<Entry> {
        const RU_ALPHABET: [char; 33] = [
            'а', 'б', 'в', 'г', 'д', 'е', 'ё', 'ж', 'з', 'и', 'й', 'к', 'л', 'м', 'н', 'о', 'п',
            'р', 'с', 'т', 'у', 'ф', 'х', 'ц', 'ч', 'ш', 'щ', 'ъ', 'ы', 'ь', 'э', 'ю', 'я',
        ];
        const EN_ALPHABET: [char; 26] = [
            'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q',
            'r', 's', 't', 'u', 'v', 'w', 'x', 'y', 'z',
        ];
        let alphabet: &[char] = match lang {
            Lang::Ru => &RU_ALPHABET,
            Lang::En => &EN_ALPHABET,
        };
        let normalized = normalize(word);
        let chars: Vec<char> = normalized.chars().collect();
        if chars.len() < 3 {
            return None;
        }
        let mut best: Option<Entry> = None;
        let mut consider = |candidate: String| {
            if candidate == normalized {
                return;
            }
            let Ok(index) = self
                .entries
                .binary_search_by(|entry| entry.word.as_str().cmp(candidate.as_str()))
            else {
                return;
            };
            let entry = &self.entries[index];
            if entry.frequency < min_frequency {
                return;
            }
            if best
                .as_ref()
                .is_none_or(|current| entry.frequency > current.frequency)
            {
                best = Some(entry.clone());
            }
        };

        for index in 0..chars.len() {
            let mut candidate = chars.clone();
            candidate.remove(index);
            consider(candidate.into_iter().collect());
        }
        for index in 0..chars.len().saturating_sub(1) {
            if chars[index] == chars[index + 1] {
                continue;
            }
            let mut candidate = chars.clone();
            candidate.swap(index, index + 1);
            consider(candidate.into_iter().collect());
        }
        for index in 0..chars.len() {
            for &letter in alphabet {
                if chars[index] == letter {
                    continue;
                }
                let mut candidate = chars.clone();
                candidate[index] = letter;
                consider(candidate.into_iter().collect());
            }
        }
        for index in 0..=chars.len() {
            for &letter in alphabet {
                let mut candidate = chars.clone();
                candidate.insert(index, letter);
                consider(candidate.into_iter().collect());
            }
        }
        best
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

pub struct Dictionaries {
    en: Dictionary,
    ru: Dictionary,
}

impl Dictionaries {
    pub fn get(lang: Lang) -> &'static Dictionary {
        let dictionaries = dictionaries();
        match lang {
            Lang::En => &dictionaries.en,
            Lang::Ru => &dictionaries.ru,
        }
    }

    #[cfg(test)]
    pub fn en(&self) -> &Dictionary {
        &self.en
    }

    #[cfg(test)]
    pub fn ru(&self) -> &Dictionary {
        &self.ru
    }
}

pub fn normalize(word: &str) -> String {
    word.trim().to_lowercase().replace(['ё', 'Ё'], "е")
}

fn is_valid_word(word: &str) -> bool {
    if word.is_empty() || word.chars().count() > 64 {
        return false;
    }
    let mut has_letter = false;
    for ch in word.chars() {
        if ch.is_alphabetic() {
            has_letter = true;
        } else if ch != '\'' && ch != '-' {
            return false;
        }
    }
    has_letter
}

fn load_dictionary(text: &str) -> Dictionary {
    Dictionary::from_text(text)
}

fn dictionaries() -> &'static Dictionaries {
    static DICTIONARIES: OnceLock<Dictionaries> = OnceLock::new();
    DICTIONARIES.get_or_init(|| Dictionaries {
        en: load_dictionary(EN_DATA),
        ru: load_dictionary(RU_DATA),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_frequency_lines_and_filters_junk() {
        let dict =
            Dictionary::from_text("hello 100\nworld 50\nbad! 3\nno-count\n\nЁлка 10\nёлка 10\n");
        assert_eq!(dict.frequency("HELLO"), 100);
        assert_eq!(dict.frequency("елка"), 10);
        assert_eq!(dict.frequency("bad!"), 0);
        assert_eq!(dict.len(), 3);
    }

    #[test]
    fn prefix_lookup_works_for_russian_and_english() {
        let ru = Dictionary::from_text("привет 100\nприветствие 10\nдом 50\n");
        assert!(ru.has_prefix("прив"));
        assert!(ru.has_prefix("привет"));
        assert!(!ru.has_prefix("привт"));
        assert_eq!(ru.best_prefix_frequency("прив"), 100);

        let en = Dictionary::from_text("hello 100\nhelp 80\n");
        assert!(en.has_prefix("hel"));
        assert!(!en.has_prefix("ghbd"));
    }

    #[test]
    fn embedded_dictionaries_contain_common_words() {
        let dictionaries = dictionaries();
        assert!(dictionaries.en().contains("hello"));
        assert!(dictionaries.en().contains("world"));
        assert!(dictionaries.ru().contains("привет"));
        assert!(dictionaries.ru().contains("здравствуйте"));
        assert!(dictionaries.ru().has_prefix("прив"));
        assert!(dictionaries.en().len() > 20_000);
        assert!(dictionaries.ru().len() > 20_000);
    }

    #[test]
    fn nearest_finds_english_and_russian_typos_in_their_alphabets() {
        let en = Dictionary::from_text("receive 500\nworld 100\n");
        assert_eq!(
            en.nearest("recieve", Lang::En, 100).map(|entry| entry.word),
            Some("receive".to_string())
        );
        assert_eq!(
            en.nearest("recxive", Lang::En, 100).map(|entry| entry.word),
            Some("receive".to_string())
        );
        assert!(en.nearest("recxive", Lang::Ru, 100).is_none());
        assert!(en.nearest("receive", Lang::En, 100).is_none());

        let ru = Dictionary::from_text("привет 500\n");
        assert_eq!(
            ru.nearest("превет", Lang::Ru, 100).map(|entry| entry.word),
            Some("привет".to_string())
        );
        assert!(ru.nearest("привет", Lang::Ru, 100).is_none());
    }
}
