//! Story-intro text for the `BADB.EXE` cutscene that plays after "1. Begin game".
//!
//! The narration is stored in `BADB.EXE` as NUL-terminated fragments placed
//! directly after the `intro.shp` filename. `BADB.EXE` prints the fragments of
//! one paragraph with its printf-style formatter; a paragraph ends at the `%P`
//! marker, which draws the buffered paragraph into the text window.
//! `INTRO.CON` is only a shape-file manifest and is not the cutscene script.

/// Paragraphs of the story intro, from the first narration line through the
/// character-selection prompt. `%P` markers and the NUL separators are removed.
#[derive(Clone, Debug, Default)]
pub struct StoryText {
    pub paragraphs: Vec<Vec<u8>>,
}

/// Number of narration paragraphs before the selection prompt.
pub const STORY_PARAGRAPHS: usize = 29;

impl StoryText {
    /// Extracts the story-intro paragraphs from the user's `BADB.EXE`.
    pub fn from_badb(badb: &[u8]) -> Self {
        let Some(anchor) = badb.windows(10).position(|w| w == b"Gathered a") else {
            return Self::default();
        };
        // Rewind to the start of that NUL-terminated fragment.
        let mut start = anchor;
        while start > 0 && badb[start - 1] != 0 {
            start -= 1;
        }
        let mut paragraphs = Vec::new();
        let mut current: Vec<u8> = Vec::new();
        let mut p = start;
        while p < badb.len() {
            let end = badb[p..].iter().position(|&b| b == 0).map(|i| p + i).unwrap_or(badb.len());
            let frag = &badb[p..end];
            if frag.is_empty() || !frag.iter().all(|&b| b == b'\n' || b == b'%' || (0x20..0x7f).contains(&b)) {
                break;
            }
            if let Some(mark) = frag.windows(2).position(|w| w == b"%P") {
                current.extend_from_slice(&frag[..mark]);
                paragraphs.push(std::mem::take(&mut current));
                if paragraphs.len() > STORY_PARAGRAPHS {
                    break;
                }
            } else {
                current.extend_from_slice(frag);
            }
            p = end + 1;
        }
        Self { paragraphs }
    }

    pub fn paragraph(&self, index: usize) -> &[u8] {
        self.paragraphs.get(index).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// Paragraphs of the ending narration in `BADB.EXE`, stored right after the
/// `end.shp` filename. Two paragraphs contain `%s`, replaced by the hero's name.
#[derive(Clone, Debug, Default)]
pub struct EndingText {
    pub paragraphs: Vec<Vec<u8>>,
}

/// Number of ending paragraphs, including the final "THE END." page.
pub const ENDING_PARAGRAPHS: usize = 45;

impl EndingText {
    /// Extracts the ending paragraphs from the user's `BADB.EXE`.
    pub fn from_badb(badb: &[u8]) -> Self {
        let Some(anchor) = badb.windows(10).position(|w| w == b"A hume sit") else {
            return Self::default();
        };
        let mut start = anchor;
        while start > 0 && badb[start - 1] != 0 {
            start -= 1;
        }
        let mut paragraphs = Vec::new();
        let mut current: Vec<u8> = Vec::new();
        let mut p = start;
        while p < badb.len() {
            let end = badb[p..].iter().position(|&b| b == 0).map(|i| p + i).unwrap_or(badb.len());
            let frag = &badb[p..end];
            if frag.is_empty() || !frag.iter().all(|&b| b == b'\n' || b == b'%' || (0x20..0x7f).contains(&b)) {
                break;
            }
            if let Some(mark) = frag.windows(2).position(|w| w == b"%P") {
                current.extend_from_slice(&frag[..mark]);
                paragraphs.push(std::mem::take(&mut current));
                if paragraphs.len() >= ENDING_PARAGRAPHS {
                    break;
                }
            } else {
                current.extend_from_slice(frag);
            }
            p = end + 1;
        }
        Self { paragraphs }
    }

    /// Paragraph `index`, with `%s` replaced by the player character's name.
    pub fn paragraph(&self, index: usize, name: &[u8]) -> Vec<u8> {
        let raw = self.paragraphs.get(index).map(Vec::as_slice).unwrap_or(&[]);
        let mut out = Vec::with_capacity(raw.len() + name.len());
        let mut i = 0;
        while i < raw.len() {
            if raw[i] == b'%' && raw.get(i + 1) == Some(&b's') {
                out.extend_from_slice(name);
                i += 2;
            } else {
                out.push(raw[i]);
                i += 1;
            }
        }
        out
    }
}

/// One entry in the plaintext INTRO.CON shape manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntroManifestEntry {
    pub file: String,
    pub flag: u32,
    pub shapes: u32,
    pub name: String,
}

/// Parses INTRO.CON. Each entry is a filename, a flag, a shape count, and a
/// =name line. A lone * separates groups. The file lists shape tables; it is
/// not the story-intro script, which lives in BADB.EXE.
pub fn parse_intro_con(bytes: &[u8]) -> Vec<IntroManifestEntry> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && *l != "*");
    let mut out = Vec::new();
    while let Some(file) = lines.next() {
        if file.starts_with('=') {
            continue;
        }
        let Some(flag) = lines.next().and_then(|v| v.parse().ok()) else { break };
        let Some(shapes) = lines.next().and_then(|v| v.parse().ok()) else { break };
        let Some(name) = lines.next() else { break };
        let name = name.strip_prefix('=').unwrap_or(name).to_string();
        out.push(IntroManifestEntry { file: file.to_string(), flag, shapes, name });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_fragments_into_paragraphs() {
        let mut exe = b"xx\0intro.shp\0".to_vec();
        exe.extend_from_slice(b"    Gathered around ");
        exe.push(0);
        exe.extend_from_slice(b"the fire.\n%P");
        exe.push(0);
        exe.extend_from_slice(b"Next one.%P");
        exe.push(0);
        let text = StoryText::from_badb(&exe);
        assert_eq!(text.paragraphs.len(), 2);
        assert_eq!(text.paragraph(0), b"    Gathered around the fire.\n");
        assert_eq!(text.paragraph(1), b"Next one.");
    }

    #[test]
    fn parses_intro_manifest() {
        let con = b"title0.shp
1
8
=title0
*
intro.shp
0
42
=intro
=
";
        let entries = parse_intro_con(con);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].file, "title0.shp");
        assert_eq!(entries[0].shapes, 8);
        assert_eq!(entries[1].name, "intro");
        assert_eq!(entries[1].shapes, 42);
    }
}
