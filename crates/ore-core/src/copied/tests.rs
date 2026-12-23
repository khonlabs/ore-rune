use super::*;

#[test]
fn emoji_are_told_from_words() {
    for emoji in ["😀", "❤️", "👩‍💻", "1️⃣", "🇹🇭", "👍🏽🎉"] {
        assert!(is_emoji(emoji), "{emoji}");
    }
    for words in ["", "1", "2026", "a cat", "แมว", "😀 smile", ":)"] {
        assert!(!is_emoji(words), "{words}");
    }
}
