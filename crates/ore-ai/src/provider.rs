//! The providers Ore asks, each with the person's own key.

/// A service whose models Ore asks, with the person's own key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    /// OpenAI's models, ChatGPT's, through its Chat Completions API.
    OpenAi,
    /// Google's Gemini models, through the Gemini API.
    Gemini,
    /// Anthropic's Claude models, through its Messages API.
    Claude,
    /// Any server that speaks OpenAI's Chat Completions API at an address the person gives: a
    /// model on this computer (Ollama, LM Studio), or a service such as OpenRouter or Groq.
    Compatible,
}

/// How a provider's API is spoken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dialect {
    /// OpenAI's Chat Completions, which compatible servers speak too.
    Chat,
    /// Gemini's `generateContent`.
    Gemini,
    /// Anthropic's Messages.
    Messages,
}

impl Provider {
    /// Every provider, in the order Settings offers them.
    pub const ALL: [Self; 4] = [Self::OpenAi, Self::Gemini, Self::Claude, Self::Compatible];

    /// What Settings calls it.
    pub fn title(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI (ChatGPT)",
            Self::Gemini => "Google Gemini",
            Self::Claude => "Anthropic Claude",
            Self::Compatible => "OpenAI-Compatible Server",
        }
    }

    /// Who it is in the middle of a sentence: "Ore sends it to Anthropic".
    pub fn who(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::Gemini => "Google",
            Self::Claude => "Anthropic",
            Self::Compatible => "the server you set up",
        }
    }

    /// The name it is kept under, in the preferences and the credential store. Never changed: what
    /// an earlier Ore kept reads by it.
    pub fn name(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Gemini => "gemini",
            Self::Claude => "claude",
            Self::Compatible => "compatible",
        }
    }

    /// The provider kept as `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| provider.name() == name)
    }

    /// Where its API is; none for a compatible server, whose address the person gives.
    pub fn base(self) -> Option<&'static str> {
        match self {
            Self::OpenAi => Some("https://api.openai.com/v1"),
            Self::Gemini => Some("https://generativelanguage.googleapis.com/v1beta"),
            Self::Claude => Some("https://api.anthropic.com/v1"),
            Self::Compatible => None,
        }
    }

    /// The page where the person makes a key; none for a compatible server, whose own says.
    pub fn key_page(self) -> Option<&'static str> {
        match self {
            Self::OpenAi => Some("https://platform.openai.com/api-keys"),
            Self::Gemini => Some("https://aistudio.google.com/apikey"),
            Self::Claude => Some("https://console.anthropic.com/settings/keys"),
            Self::Compatible => None,
        }
    }

    /// Whether it answers only with a key. A compatible server may need none: one on this
    /// computer seldom does.
    pub fn needs_key(self) -> bool {
        self != Self::Compatible
    }

    /// Where it is among [`Provider::ALL`], for what is kept for each provider.
    pub(crate) fn index(self) -> usize {
        match self {
            Self::OpenAi => 0,
            Self::Gemini => 1,
            Self::Claude => 2,
            Self::Compatible => 3,
        }
    }

    pub(crate) fn dialect(self) -> Dialect {
        match self {
            Self::OpenAi | Self::Compatible => Dialect::Chat,
            Self::Gemini => Dialect::Gemini,
            Self::Claude => Dialect::Messages,
        }
    }
}
