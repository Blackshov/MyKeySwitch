//! Physical scan-code to character mapping for the standard US and Russian
//! (ЙЦУКЕН) layouts. Low-level hooks expose scan codes, so the mapping does not
//! depend on the virtual-key codes chosen by the active layout.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Ru,
}

impl Lang {
    pub fn other(self) -> Self {
        match self {
            Self::En => Self::Ru,
            Self::Ru => Self::En,
        }
    }

    pub fn from_langid(langid: u16) -> Option<Self> {
        match langid & 0x3FF {
            0x09 => Some(Self::En),
            0x19 => Some(Self::Ru),
            _ => None,
        }
    }
}

/// scan code, unshifted letter, Russian letter
const LETTERS: [(u8, char, char); 26] = [
    (0x10, 'q', 'й'),
    (0x11, 'w', 'ц'),
    (0x12, 'e', 'у'),
    (0x13, 'r', 'к'),
    (0x14, 't', 'е'),
    (0x15, 'y', 'н'),
    (0x16, 'u', 'г'),
    (0x17, 'i', 'ш'),
    (0x18, 'o', 'щ'),
    (0x19, 'p', 'з'),
    (0x1E, 'a', 'ф'),
    (0x1F, 's', 'ы'),
    (0x20, 'd', 'в'),
    (0x21, 'f', 'а'),
    (0x22, 'g', 'п'),
    (0x23, 'h', 'р'),
    (0x24, 'j', 'о'),
    (0x25, 'k', 'л'),
    (0x26, 'l', 'д'),
    (0x2C, 'z', 'я'),
    (0x2D, 'x', 'ч'),
    (0x2E, 'c', 'с'),
    (0x2F, 'v', 'м'),
    (0x30, 'b', 'и'),
    (0x31, 'n', 'т'),
    (0x32, 'm', 'ь'),
];

pub fn char_for(scan: u8, shifted: bool, caps: bool, lang: Lang) -> Option<char> {
    if let Some((_, en, ru)) = LETTERS.iter().find(|(code, _, _)| *code == scan) {
        let base = match lang {
            Lang::En => *en,
            Lang::Ru => *ru,
        };
        let uppercase = shifted ^ caps;
        return Some(if uppercase {
            base.to_uppercase().next().unwrap_or(base)
        } else {
            base
        });
    }

    let shift = if shifted { 1 } else { 0 };
    let pair: [char; 2] = match scan {
        0x29 => match lang {
            Lang::En => ['`', '~'],
            Lang::Ru => ['ё', 'Ё'],
        },
        0x02 => match lang {
            Lang::En => ['1', '!'],
            Lang::Ru => ['1', '!'],
        },
        0x03 => match lang {
            Lang::En => ['2', '@'],
            Lang::Ru => ['2', '"'],
        },
        0x04 => match lang {
            Lang::En => ['3', '#'],
            Lang::Ru => ['3', '№'],
        },
        0x05 => match lang {
            Lang::En => ['4', '$'],
            Lang::Ru => ['4', ';'],
        },
        0x06 => match lang {
            Lang::En => ['5', '%'],
            Lang::Ru => ['5', '%'],
        },
        0x07 => match lang {
            Lang::En => ['6', '^'],
            Lang::Ru => ['6', ':'],
        },
        0x08 => match lang {
            Lang::En => ['7', '&'],
            Lang::Ru => ['7', '?'],
        },
        0x09 => match lang {
            Lang::En => ['8', '*'],
            Lang::Ru => ['8', '*'],
        },
        0x0A => match lang {
            Lang::En => ['9', '('],
            Lang::Ru => ['9', '('],
        },
        0x0B => match lang {
            Lang::En => ['0', ')'],
            Lang::Ru => ['0', ')'],
        },
        0x0C => ['-', '_'],
        0x0D => ['=', '+'],
        0x1A => match lang {
            Lang::En => ['[', '{'],
            Lang::Ru => ['х', 'Х'],
        },
        0x1B => match lang {
            Lang::En => [']', '}'],
            Lang::Ru => ['ъ', 'Ъ'],
        },
        0x27 => match lang {
            Lang::En => [';', ':'],
            Lang::Ru => ['ж', 'Ж'],
        },
        0x28 => match lang {
            Lang::En => ['\'', '"'],
            Lang::Ru => ['э', 'Э'],
        },
        0x2B => match lang {
            Lang::En => ['\\', '|'],
            Lang::Ru => ['\\', '|'],
        },
        0x33 => match lang {
            Lang::En => [',', '<'],
            Lang::Ru => ['б', 'Б'],
        },
        0x34 => match lang {
            Lang::En => ['.', '>'],
            Lang::Ru => ['ю', 'Ю'],
        },
        0x35 => match lang {
            Lang::En => ['/', '?'],
            Lang::Ru => ['.', ','],
        },
        0x39 => [' ', ' '],
        0x56 => match lang {
            Lang::En => ['\\', '|'],
            Lang::Ru => ['/', '%'],
        },
        _ => return None,
    };
    Some(pair[shift])
}

pub fn trigger_char(scan: u8, shifted: bool, caps: bool, lang: Lang) -> Option<char> {
    match scan {
        0x1C => Some('\n'),
        0x0F => Some('\t'),
        _ => char_for(scan, shifted, caps, lang),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_standard_letter_rows() {
        assert_eq!(char_for(0x22, false, false, Lang::En), Some('g'));
        assert_eq!(char_for(0x22, false, false, Lang::Ru), Some('п'));
        assert_eq!(char_for(0x23, false, false, Lang::Ru), Some('р'));
        assert_eq!(char_for(0x30, false, false, Lang::Ru), Some('и'));
        assert_eq!(char_for(0x20, false, false, Lang::Ru), Some('в'));
        assert_eq!(char_for(0x14, false, false, Lang::Ru), Some('е'));
        assert_eq!(char_for(0x31, false, false, Lang::Ru), Some('т'));
    }

    #[test]
    fn maps_ghbdtn_to_privet() {
        let word: String = [0x22u8, 0x23, 0x30, 0x20, 0x14, 0x31]
            .into_iter()
            .filter_map(|scan| char_for(scan, false, false, Lang::Ru))
            .collect();
        assert_eq!(word, "привет");
    }

    #[test]
    fn preserves_case_and_caps() {
        assert_eq!(char_for(0x22, true, false, Lang::Ru), Some('П'));
        assert_eq!(char_for(0x22, false, true, Lang::Ru), Some('П'));
        assert_eq!(char_for(0x22, true, true, Lang::Ru), Some('п'));
        assert_eq!(char_for(0x22, true, false, Lang::En), Some('G'));
    }

    #[test]
    fn maps_russian_punctuation() {
        assert_eq!(char_for(0x27, false, false, Lang::Ru), Some('ж'));
        assert_eq!(char_for(0x28, false, false, Lang::Ru), Some('э'));
        assert_eq!(char_for(0x33, false, false, Lang::Ru), Some('б'));
        assert_eq!(char_for(0x34, false, false, Lang::Ru), Some('ю'));
        assert_eq!(char_for(0x35, false, false, Lang::Ru), Some('.'));
        assert_eq!(char_for(0x35, true, false, Lang::Ru), Some(','));
        assert_eq!(char_for(0x29, false, false, Lang::Ru), Some('ё'));
    }

    #[test]
    fn classifies_language_ids() {
        assert_eq!(Lang::from_langid(0x0419), Some(Lang::Ru));
        assert_eq!(Lang::from_langid(0x0409), Some(Lang::En));
        assert_eq!(Lang::from_langid(0x0809), Some(Lang::En));
        assert_eq!(Lang::from_langid(0x0407), None);
    }
}
