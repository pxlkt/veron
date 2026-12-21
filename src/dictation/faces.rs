//! Smileys said aloud: "colon three" is :3 and "smiley face" is :).
/// What a face is called, before "face" or "emoji".
const NAMED: [(&[&str], &str); 11] = [
    (&["smiley", "smily", "smiling"], ":)"),
    (&["happy", "grinning"], ":D"),
    (&["sad", "frowny", "frowning"], ":("),
    (&["winky", "winking"], ";)"),
    (&["crying"], ":'("),
    (&["angry"], ">:("),
    (&["laughing"], "XD"),
    (&["surprised", "shocked"], ":O"),
    (&["tongue"], ":P"),
    (&["cat", "kitty"], ":3"),
    (&["heart"], "<3"),
];
const KINDS: [&str; 3] = ["face", "emoji", "emoticon"];
const EYES: [(&str, char); 2] = [("colon", ':'), ("semicolon", ';')];
const MOUTHS: [(&[&str], char); 5] = [
    (&["three", "3"], '3'),
    (&["d", "dee"], 'D'),
    (&["p", "pee"], 'P'),
    (&["o", "oh"], 'O'),
    (&["parenthesis", "paren"], ')'),
];
/// After one of these a face is spoken of, not made: "he drew a sad face".
const SPOKEN_OF: [&str; 12] = [
    "a", "an", "the", "this", "that", "my", "your", "his", "her", "its", "our", "their",
];
/// Whether `word` may be the first of the two words of a face, after `before`.
/// Words are lowercase and without punctuation.
pub fn opens(word: &str, before: &str) -> bool {
    !SPOKEN_OF.contains(&before)
        && (EYES.iter().any(|e| e.0 == word) || NAMED.iter().any(|n| n.0.contains(&word)))
}
/// The face a name and its kind make in one word, as in "winkyface".
pub fn joined(word: &str, before: &str) -> Option<String> {
    let mut names = NAMED.iter().flat_map(|n| n.0);
    let name = names.find(|n| KINDS.iter().any(|k| word.strip_prefix(**n) == Some(k)))?;
    let kind = &word[name.len()..];
    face(name, kind).filter(|_| opens(name, before))
}
/// The face two words name.
pub fn face(first: &str, second: &str) -> Option<String> {
    if let Some((_, eyes)) = EYES.iter().find(|e| e.0 == first) {
        let (_, mouth) = MOUTHS.iter().find(|m| m.0.contains(&second))?;
        return Some([*eyes, *mouth].iter().collect());
    }
    let (_, face) = NAMED.iter().find(|n| n.0.contains(&first))?;
    KINDS.contains(&second).then(|| (*face).into())
}
