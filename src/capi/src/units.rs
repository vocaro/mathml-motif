//! Places in a text in UTF-16 units, as Swift, Kotlin and C# count them, and in bytes of UTF-8, as the
//! library does. A token may have many marks, so a place is found from an index of the text, which is
//! read once, and not from the start of the text for each.

/// How many UTF-16 units apart the characters of an index are.
const STEP: usize = 256;

/// The character of `text` that has each `STEP`th UTF-16 unit: where it starts, in bytes, and how many
/// units are before it.
pub(crate) fn index(text: &str) -> Vec<(usize, usize)> {
    let mut known = Vec::new();
    let mut units = 0;
    for (start, character) in text.char_indices() {
        let end = units + character.len_utf16();
        if known.len() * STEP < end {
            known.push((start, units));
        }
        units = end;
    }
    known
}

/// The place in `text`, whose index is `known`, that is `offset` UTF-16 units from its start, in
/// bytes: clamped to the text, and inside a surrogate pair, before it.
pub(crate) fn bytes_at(text: &str, known: &[(usize, usize)], offset: usize) -> usize {
    let Some(&(start, before)) = known.get(offset / STEP).or(known.last()) else { return text.len() };
    let mut units = before;
    for (index, character) in text[start..].char_indices() {
        units += character.len_utf16();
        if units > offset {
            return start + index;
        }
    }
    text.len()
}

/// How many UTF-16 units of `text`, whose index is `known`, are before the place that is `offset`
/// bytes from its start: clamped to the text, and inside a character, before it.
pub(crate) fn units_before(text: &str, known: &[(usize, usize)], offset: usize) -> usize {
    let mut end = offset.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let (start, before) = known[..known.partition_point(|&(start, _)| start <= end)].last().copied().unwrap_or((0, 0));
    before + text[start..end].encode_utf16().count()
}
