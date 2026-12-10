//! The languages the assistant answers and translates in, and a look at which a text is written
//! in, by its letters alone.

/// A language the person can have the assistant answer in, or translate into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Thai,
    English,
    Japanese,
    Chinese,
    Korean,
    Vietnamese,
    Indonesian,
    Malay,
    Hindi,
    Arabic,
    French,
    German,
    Spanish,
    Portuguese,
    Italian,
    Dutch,
    Russian,
}

/// The letters a text is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Script {
    Latin,
    Thai,
    /// Chinese characters with none of Japan's syllables among them.
    Han,
    /// Japanese: its syllables, with or without Chinese characters.
    Kana,
    Hangul,
    Devanagari,
    Arabic,
    Cyrillic,
}

/// How many letters a text needs before its script says anything: a name or a number alone
/// doesn't.
const LEAST_LETTERS: usize = 24;

impl Language {
    /// Every language, in the order Settings offers them.
    pub const ALL: [Self; 17] = [
        Self::Thai,
        Self::English,
        Self::Japanese,
        Self::Chinese,
        Self::Korean,
        Self::Vietnamese,
        Self::Indonesian,
        Self::Malay,
        Self::Hindi,
        Self::Arabic,
        Self::French,
        Self::German,
        Self::Spanish,
        Self::Portuguese,
        Self::Italian,
        Self::Dutch,
        Self::Russian,
    ];

    /// Its name in English, as Ore's menus and a model's instructions say it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Thai => "Thai",
            Self::English => "English",
            Self::Japanese => "Japanese",
            Self::Chinese => "Chinese",
            Self::Korean => "Korean",
            Self::Vietnamese => "Vietnamese",
            Self::Indonesian => "Indonesian",
            Self::Malay => "Malay",
            Self::Hindi => "Hindi",
            Self::Arabic => "Arabic",
            Self::French => "French",
            Self::German => "German",
            Self::Spanish => "Spanish",
            Self::Portuguese => "Portuguese",
            Self::Italian => "Italian",
            Self::Dutch => "Dutch",
            Self::Russian => "Russian",
        }
    }

    /// Its name as those who write it call it.
    pub fn own_name(self) -> &'static str {
        match self {
            Self::Thai => "ไทย",
            Self::English => "English",
            Self::Japanese => "日本語",
            Self::Chinese => "中文",
            Self::Korean => "한국어",
            Self::Vietnamese => "Tiếng Việt",
            Self::Indonesian => "Bahasa Indonesia",
            Self::Malay => "Bahasa Melayu",
            Self::Hindi => "हिन्दी",
            Self::Arabic => "العربية",
            Self::French => "Français",
            Self::German => "Deutsch",
            Self::Spanish => "Español",
            Self::Portuguese => "Português",
            Self::Italian => "Italiano",
            Self::Dutch => "Nederlands",
            Self::Russian => "Русский",
        }
    }

    /// The code it is kept under in the preferences. Never changed: what an earlier Ore kept
    /// reads by it.
    pub fn code(self) -> &'static str {
        match self {
            Self::Thai => "th",
            Self::English => "en",
            Self::Japanese => "ja",
            Self::Chinese => "zh",
            Self::Korean => "ko",
            Self::Vietnamese => "vi",
            Self::Indonesian => "id",
            Self::Malay => "ms",
            Self::Hindi => "hi",
            Self::Arabic => "ar",
            Self::French => "fr",
            Self::German => "de",
            Self::Spanish => "es",
            Self::Portuguese => "pt",
            Self::Italian => "it",
            Self::Dutch => "nl",
            Self::Russian => "ru",
        }
    }

    /// The language kept as `code`, if it is one.
    pub fn coded(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| language.code() == code)
    }

    /// The letters it is written in.
    pub fn script(self) -> Script {
        match self {
            Self::Thai => Script::Thai,
            Self::Japanese => Script::Kana,
            Self::Chinese => Script::Han,
            Self::Korean => Script::Hangul,
            Self::Hindi => Script::Devanagari,
            Self::Arabic => Script::Arabic,
            Self::Russian => Script::Cyrillic,
            Self::English
            | Self::Vietnamese
            | Self::Indonesian
            | Self::Malay
            | Self::French
            | Self::German
            | Self::Spanish
            | Self::Portuguese
            | Self::Italian
            | Self::Dutch => Script::Latin,
        }
    }

    /// Whether `text` is plainly in another language than this one: written in other letters.
    /// False where the letters can't tell (French for an English reader), and for a text too
    /// short to say.
    pub fn is_foreign(self, text: &str) -> bool {
        Script::of(text).is_some_and(|script| script != self.script())
    }
}

impl Script {
    /// The letters most of `text` is written in; none for a text with too few letters to say.
    pub fn of(text: &str) -> Option<Self> {
        let mut counts = [0usize; 8];
        let mut letters = 0;
        for script in text.chars().filter_map(Self::of_char) {
            counts[script as usize] += 1;
            letters += 1;
        }
        if letters < LEAST_LETTERS {
            return None;
        }
        // Japanese is written mostly in Chinese characters, told apart by its own syllables.
        if counts[Self::Kana as usize] * 20 >= letters {
            return Some(Self::Kana);
        }
        const ALL: [Script; 8] = [
            Script::Latin,
            Script::Thai,
            Script::Han,
            Script::Kana,
            Script::Hangul,
            Script::Devanagari,
            Script::Arabic,
            Script::Cyrillic,
        ];
        ALL.into_iter().max_by_key(|script| counts[*script as usize])
    }

    /// The script `c` is a letter of; none for digits, marks, space and letters of scripts Ore
    /// doesn't tell apart.
    fn of_char(c: char) -> Option<Self> {
        Some(match c {
            'a'..='z' | 'A'..='Z' | '\u{00C0}'..='\u{024F}' | '\u{1E00}'..='\u{1EFF}' => Self::Latin,
            '\u{0E01}'..='\u{0E3A}' | '\u{0E40}'..='\u{0E4E}' => Self::Thai,
            '\u{3040}'..='\u{30FF}' | '\u{31F0}'..='\u{31FF}' => Self::Kana,
            '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' => Self::Han,
            '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{AC00}'..='\u{D7AF}' => Self::Hangul,
            '\u{0900}'..='\u{097F}' => Self::Devanagari,
            '\u{0600}'..='\u{06FF}' | '\u{0750}'..='\u{077F}' => Self::Arabic,
            '\u{0400}'..='\u{052F}' => Self::Cyrillic,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests;
