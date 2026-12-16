//! Text transformations used by the selection commands and the tray menu.

use crate::keymap::{self, Lang};

const PUNCTUATION_SCANS: [u8; 14] = [
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x0D, 0x1A, 0x1B,
];
const TAIL_SCANS: [u8; 7] = [0x27, 0x28, 0x2B, 0x33, 0x34, 0x35, 0x56];

fn mapped_char(ch: char, from: Lang, to: Lang) -> Option<char> {
    let scans = (0x10u8..=0x32).chain(PUNCTUATION_SCANS).chain(TAIL_SCANS);
    for scan in scans {
        for shifted in [false, true] {
            if keymap::char_for(scan, shifted, false, from) == Some(ch) {
                if let Some(mapped) = keymap::char_for(scan, shifted, false, to) {
                    return Some(mapped);
                }
            }
        }
    }
    None
}

pub fn convert_layout(text: &str, from: Lang, to: Lang) -> String {
    text.chars()
        .map(|ch| mapped_char(ch, from, to).unwrap_or(ch))
        .collect()
}

fn is_cyrillic(ch: char) -> bool {
    matches!(ch, 'А'..='я' | 'Ё' | 'ё')
}

fn is_latin(ch: char) -> bool {
    ch.is_ascii_alphabetic()
}

pub fn to_other_layout(text: &str) -> Option<String> {
    let cyrillic = text.chars().filter(|ch| is_cyrillic(*ch)).count();
    let latin = text.chars().filter(|ch| is_latin(*ch)).count();
    let (from, to) = match (cyrillic, latin) {
        (0, 0) => return None,
        (0, _) => (Lang::En, Lang::Ru),
        (_, 0) => (Lang::Ru, Lang::En),
        (cyrillic, latin) if cyrillic >= latin => (Lang::Ru, Lang::En),
        _ => (Lang::En, Lang::Ru),
    };
    let converted = convert_layout(text, from, to);
    (converted != text).then_some(converted)
}

fn append_lower(result: &mut String, ch: char) {
    result.extend(ch.to_lowercase());
}

fn append_upper(result: &mut String, ch: char) {
    result.extend(ch.to_uppercase());
}

fn title_case(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut start_of_word = true;
    for ch in text.chars() {
        if ch.is_alphabetic() {
            if start_of_word {
                append_upper(&mut result, ch);
            } else {
                append_lower(&mut result, ch);
            }
            start_of_word = false;
        } else {
            if ch.is_whitespace()
                || matches!(
                    ch,
                    '.' | ',' | '!' | '?' | ';' | ':' | '(' | '[' | '"' | '\'' | '«' | '—' | '-'
                )
            {
                start_of_word = true;
            }
            result.push(ch);
        }
    }
    result
}

pub fn cycle_case(text: &str) -> String {
    let cased: Vec<char> = text.chars().filter(|ch| ch.is_alphabetic()).collect();
    if cased.is_empty() {
        return text.to_string();
    }
    let all_upper = cased.iter().all(|ch| ch.is_uppercase());
    let all_lower = cased.iter().all(|ch| ch.is_lowercase());
    if all_upper {
        text.to_lowercase()
    } else if all_lower {
        title_case(text)
    } else {
        text.to_uppercase()
    }
}

const RU_TO_LATIN: [(char, &str); 33] = [
    ('а', "a"),
    ('б', "b"),
    ('в', "v"),
    ('г', "g"),
    ('д', "d"),
    ('е', "e"),
    ('ё', "yo"),
    ('ж', "zh"),
    ('з', "z"),
    ('и', "i"),
    ('й', "y"),
    ('к', "k"),
    ('л', "l"),
    ('м', "m"),
    ('н', "n"),
    ('о', "o"),
    ('п', "p"),
    ('р', "r"),
    ('с', "s"),
    ('т', "t"),
    ('у', "u"),
    ('ф', "f"),
    ('х', "kh"),
    ('ц', "ts"),
    ('ч', "ch"),
    ('ш', "sh"),
    ('щ', "shch"),
    ('ъ', ""),
    ('ы', "y"),
    ('ь', ""),
    ('э', "e"),
    ('ю', "yu"),
    ('я', "ya"),
];

fn ru_to_latin(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for ch in text.chars() {
        let lower = ch.to_lowercase().next().unwrap_or(ch);
        if let Some((_, latin)) = RU_TO_LATIN.iter().find(|(source, _)| *source == lower) {
            if ch.is_uppercase() {
                let mut upper = latin.chars();
                if let Some(first) = upper.next() {
                    append_upper(&mut result, first);
                    result.push_str(upper.as_str());
                    continue;
                }
            }
            result.push_str(latin);
        } else {
            result.push(ch);
        }
    }
    result
}

const LATIN_TO_RU: &[(&str, &str)] = &[
    ("shch", "щ"),
    ("sch", "щ"),
    ("zh", "ж"),
    ("kh", "х"),
    ("ts", "ц"),
    ("ch", "ч"),
    ("sh", "ш"),
    ("yo", "ё"),
    ("yu", "ю"),
    ("ya", "я"),
    ("ye", "е"),
    ("a", "а"),
    ("b", "б"),
    ("c", "ц"),
    ("d", "д"),
    ("e", "е"),
    ("f", "ф"),
    ("g", "г"),
    ("h", "х"),
    ("i", "и"),
    ("j", "дж"),
    ("k", "к"),
    ("l", "л"),
    ("m", "м"),
    ("n", "н"),
    ("o", "о"),
    ("p", "п"),
    ("q", "к"),
    ("r", "р"),
    ("s", "с"),
    ("t", "т"),
    ("u", "у"),
    ("v", "в"),
    ("w", "в"),
    ("x", "кс"),
    ("y", "ы"),
    ("z", "з"),
    ("'", "ь"),
];

fn latin_to_ru(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut result = String::with_capacity(text.len());
    let mut index = 0;
    while index < chars.len() {
        let mut matched = false;
        for (latin, cyrillic) in LATIN_TO_RU {
            let length = latin.chars().count();
            if index + length > chars.len() {
                continue;
            }
            let candidate: String = chars[index..index + length]
                .iter()
                .flat_map(|ch| ch.to_lowercase())
                .collect();
            if candidate == *latin {
                if chars[index].is_uppercase() {
                    let upper: String = cyrillic.to_uppercase();
                    result.push_str(&upper);
                } else {
                    result.push_str(cyrillic);
                }
                index += length;
                matched = true;
                break;
            }
        }
        if !matched {
            result.push(chars[index]);
            index += 1;
        }
    }
    result
}

pub fn transliterate(text: &str) -> Option<String> {
    let cyrillic = text.chars().any(is_cyrillic);
    let latin = text.chars().any(is_latin);
    let converted = if cyrillic {
        ru_to_latin(text)
    } else if latin {
        latin_to_ru(text)
    } else {
        return None;
    };
    (converted != text).then_some(converted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_layout_in_both_directions() {
        assert_eq!(convert_layout("ghbdtn", Lang::En, Lang::Ru), "привет");
        assert_eq!(convert_layout("привет", Lang::Ru, Lang::En), "ghbdtn");
        assert_eq!(convert_layout("Ghbdtn", Lang::En, Lang::Ru), "Привет");
        assert_eq!(convert_layout("ghbdtn?", Lang::En, Lang::Ru), "привет,");
    }

    #[test]
    fn detects_the_script() {
        assert_eq!(to_other_layout("ghbdtn").as_deref(), Some("привет"));
        assert_eq!(to_other_layout("привет").as_deref(), Some("ghbdtn"));
        assert_eq!(to_other_layout("123 ,.!").as_deref(), None);
    }

    #[test]
    fn cycles_case() {
        assert_eq!(cycle_case("привет"), "Привет");
        assert_eq!(cycle_case("Привет"), "ПРИВЕТ");
        assert_eq!(cycle_case("ПРИВЕТ"), "привет");
        assert_eq!(cycle_case("привет мир"), "Привет Мир");
    }

    #[test]
    fn transliterates_russian_and_back() {
        assert_eq!(transliterate("привет").as_deref(), Some("privet"));
        assert_eq!(transliterate("Привет").as_deref(), Some("Privet"));
        assert_eq!(transliterate("shchuka").as_deref(), Some("щука"));
        assert_eq!(transliterate("123").as_deref(), None);
    }
}
