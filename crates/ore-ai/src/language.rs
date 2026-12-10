//! The languages the assistant answers and translates in, and a look at which a text is written
//! in: by its letters, and among those that share theirs by its commonest small words.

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

    /// Its name as a menu of languages offers it: as its writers call it, then in English where
    /// that differs.
    pub fn title(self) -> String {
        match (self.own_name(), self.name()) {
            (own, english) if own == english => own.to_owned(),
            (own, english) => format!("{own} · {english}"),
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

    /// The language `text` is plainly written in: told by its letters where one language Ore
    /// knows writes in them, else by its commonest small words. None for a text too short to
    /// say, and for one that could be either of two.
    pub fn of(text: &str) -> Option<Self> {
        match Script::of(text)? {
            Script::Latin => by_words(text),
            script => Self::ALL.into_iter().find(|language| language.script() == script),
        }
    }

    /// The language a system set to `locale` reads in, a tag such as `th-TH` or `pt_BR`.
    pub fn of_locale(locale: &str) -> Option<Self> {
        let code = locale.split(['-', '_', '.']).next().unwrap_or_default().to_ascii_lowercase();
        Self::coded(&code)
    }

    /// The commonest small words of a language written in Latin letters, which tell it from the
    /// others: none for one written in letters of its own.
    fn small_words(self) -> &'static [&'static str] {
        match self {
            Self::English => &[
                "the", "and", "of", "to", "is", "in", "that", "for", "you", "with", "this", "have", "are", "we", "it",
                "be", "on", "not", "will", "your",
            ],
            Self::French => &[
                "le", "la", "les", "et", "des", "est", "une", "un", "que", "pour", "dans", "vous", "nous", "pas", "du",
                "au", "je", "ce", "sur", "avec",
            ],
            Self::German => &[
                "der", "die", "das", "und", "ist", "nicht", "mit", "für", "ich", "sie", "wir", "ein", "eine", "auf",
                "den", "zu", "von", "es", "dass", "auch",
            ],
            Self::Spanish => &[
                "el", "la", "los", "las", "y", "que", "es", "por", "para", "con", "una", "un", "del", "no", "se", "en",
                "lo", "su", "al", "como",
            ],
            Self::Portuguese => &[
                "o", "a", "os", "as", "e", "que", "não", "para", "com", "uma", "um", "do", "da", "em", "você", "no",
                "na", "se", "por", "mais",
            ],
            Self::Italian => &[
                "il", "la", "di", "che", "è", "per", "non", "una", "un", "con", "del", "sono", "gli", "della", "le",
                "in", "ho", "si", "ci", "anche",
            ],
            Self::Dutch => &[
                "de", "het", "een", "en", "van", "is", "dat", "niet", "met", "voor", "ik", "je", "op", "te", "zijn",
                "we", "wij", "aan", "ook", "maar",
            ],
            Self::Vietnamese => &[
                "và", "của", "là", "không", "có", "cho", "được", "những", "một", "tôi", "anh", "chị", "em", "với",
                "này", "đã", "sẽ", "trong", "các", "để",
            ],
            Self::Indonesian => &[
                "yang", "dan", "di", "ini", "itu", "untuk", "dengan", "tidak", "saya", "anda", "dari", "akan", "kami",
                "bisa", "sudah", "karena", "ke", "pada", "atau", "juga",
            ],
            Self::Malay => &[
                "yang", "dan", "di", "ini", "itu", "untuk", "dengan", "tidak", "saya", "anda", "dari", "akan", "kami",
                "boleh", "sudah", "kerana", "ke", "pada", "atau", "juga",
            ],
            Self::Thai | Self::Japanese | Self::Chinese | Self::Korean | Self::Hindi | Self::Arabic | Self::Russian => {
                &[]
            }
        }
    }
}

/// How many of a language's small words a text needs before they say anything.
const LEAST_SMALL_WORDS: usize = 3;

/// The language written in Latin letters whose small words `text` uses most: none unless it uses
/// a few, and twice as many as any other's, so two that share their words leave it unsaid.
fn by_words(text: &str) -> Option<Language> {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphabetic()).filter(|word| !word.is_empty()).collect();
    let mut counted: Vec<(usize, Language)> = Language::ALL
        .into_iter()
        .map(|language| (words.iter().filter(|word| language.small_words().contains(word)).count(), language))
        .collect();
    counted.sort_by_key(|&(count, _)| std::cmp::Reverse(count));
    let [(most, language), (next, _), ..] = counted[..] else { return None };
    (most >= LEAST_SMALL_WORDS && most >= 2 * next).then_some(language)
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
