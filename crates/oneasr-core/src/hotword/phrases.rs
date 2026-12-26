use std::sync::OnceLock;

static ASSET: &[u8] = include_bytes!("assets/phrases.bin");

const MAGIC: &[u8; 8] = b"PYPHRS\x01\x00";

struct Entry {
    phrase: &'static str,

    off: u32,

    len: u8,
}

pub struct PhraseDict {
    syllables: Vec<&'static str>,
    entries: Vec<Entry>,

    flat: Vec<u16>,
}

static DICT: OnceLock<PhraseDict> = OnceLock::new();

#[inline]
pub fn dict() -> &'static PhraseDict {
    DICT.get_or_init(PhraseDict::parse)
}

struct Reader {
    buf: &'static [u8],
    pos: usize,
}

impl Reader {
    fn new(buf: &'static [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn u8(&mut self) -> Option<u8> {
        let b = *self.buf.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    fn u16(&mut self) -> Option<u16> {
        let s = self.buf.get(self.pos..self.pos + 2)?;
        self.pos += 2;
        Some(u16::from_le_bytes([s[0], s[1]]))
    }

    fn u32(&mut self) -> Option<u32> {
        let s = self.buf.get(self.pos..self.pos + 4)?;
        self.pos += 4;
        Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn take(&mut self, n: usize) -> Option<&'static [u8]> {
        let s = self.buf.get(self.pos..self.pos + n)?;
        self.pos += n;
        Some(s)
    }

    fn str_at(&self, start: usize, len: usize) -> Option<&'static str> {
        let s = self.buf.get(start..start + len)?;
        std::str::from_utf8(s).ok()
    }
}

impl PhraseDict {
    fn parse() -> Self {
        let mut r = Reader::new(ASSET);
        let magic = r.take(8).expect("phrases.bin 过短");
        assert_eq!(
            magic, MAGIC,
            "phrases.bin 格式不匹配，请重新运行 tools/export_phrases.py"
        );

        let n_syll = r.u32().expect("缺少音节数") as usize;
        let n_entry = r.u32().expect("缺少词条数") as usize;

        let mut syllables = Vec::with_capacity(n_syll);
        for _ in 0..n_syll {
            let len = r.u8().expect("音节长度缺失") as usize;
            let start = r.pos;
            let s = r.str_at(start, len).expect("音节不是合法 UTF-8");
            r.pos += len;
            syllables.push(s);
        }

        let mut entries = Vec::with_capacity(n_entry);
        let mut flat = Vec::new();
        for _ in 0..n_entry {
            let plen = r.u16().expect("词长缺失") as usize;
            let phrase = r.str_at(r.pos, plen).expect("词文本不是合法 UTF-8");
            r.pos += plen;
            let nchars = r.u8().expect("字数缺失");
            let off = flat.len() as u32;
            for _ in 0..nchars {
                let idx = r.u16().expect("音节下标缺失");
                assert!(
                    (idx as usize) < syllables.len(),
                    "音节下标 {idx} 越界（共 {} 个）",
                    syllables.len()
                );
                flat.push(idx);
            }
            entries.push(Entry {
                phrase,
                off,
                len: nchars,
            });
        }

        Self {
            syllables,
            entries,
            flat,
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn syllables(&self) -> usize {
        self.syllables.len()
    }

    pub fn get(&self, word: &str) -> Option<impl Iterator<Item = &'static str> + '_> {
        let e = self.entries.get(self.lower_bound(word))?;
        if e.phrase != word {
            return None;
        }
        let (flat, syls) = (&self.flat, &self.syllables);
        Some((0..e.len as usize).map(move |k| syls[flat[e.off as usize + k] as usize]))
    }

    #[inline]
    pub fn is_prefix(&self, prefix: &str) -> bool {
        if prefix.is_empty() {
            return false;
        }
        let i = self.lower_bound(prefix);
        self.entries
            .get(i)
            .is_some_and(|e| e.phrase.starts_with(prefix))
    }

    #[inline]
    fn lower_bound(&self, key: &str) -> usize {
        self.entries.partition_point(|e| e.phrase < key)
    }

    pub fn cut(&self, text: &[char]) -> Vec<(usize, usize)> {
        let n = text.len();

        let mut bytes: Vec<u8> = Vec::with_capacity(n * 3);
        let mut offsets: Vec<usize> = Vec::with_capacity(n + 1);
        for &c in text {
            offsets.push(bytes.len());
            let mut buf = [0u8; 4];
            bytes.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
        offsets.push(bytes.len());
        let key = |a: usize, b: usize| -> &str {
            std::str::from_utf8(&bytes[offsets[a]..offsets[b]])
                .expect("字符边界切片必然是合法 UTF-8")
        };

        let mut out: Vec<(usize, usize)> = Vec::new();
        let mut remain = 0usize;

        while remain < n {
            let mut last_valid = 0usize;
            let mut broke = false;

            for index in 0..(n - remain) {
                let len = index + 1;
                let word = key(remain, remain + len);
                if self.is_prefix(word) {
                    if self
                        .entries
                        .get(self.lower_bound(word))
                        .is_some_and(|e| e.phrase == word)
                    {
                        last_valid = len;
                    }
                } else {
                    if last_valid > 0 {
                        out.push((remain, remain + last_valid));
                        remain += last_valid;
                    } else {
                        out.push((remain, remain + 1));
                        remain += 1;
                    }
                    broke = true;
                    break;
                }
            }

            if !broke {
                if last_valid > 0 {
                    out.push((remain, remain + last_valid));
                    remain += last_valid;
                } else {
                    for i in remain..n {
                        out.push((i, i + 1));
                    }
                    break;
                }
            }
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut_str(text: &str) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        dict()
            .cut(&chars)
            .into_iter()
            .map(|(a, b)| chars[a..b].iter().collect())
            .collect()
    }

    fn phrase(text: &str) -> Vec<String> {
        let d = dict();
        let v: Vec<String> = d
            .get(text)
            .map(|it| it.map(|s| s.to_string()).collect())
            .unwrap_or_default();
        v
    }

    #[test]
    fn asset_parses() {
        let d = dict();
        assert_eq!(d.len(), 47111, "词条数应与导出脚本一致");
        assert_eq!(d.syllables(), 1247, "音节数应与导出脚本一致");
    }

    #[test]
    fn asset_matches_its_manifest() {
        use sha2::{Digest, Sha256};

        let manifest: serde_json::Value =
            serde_json::from_str(include_str!("assets/phrases.manifest.json"))
                .expect("manifest 必须是合法 JSON");
        let digest = Sha256::digest(ASSET)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        assert_eq!(
            manifest["sha256"].as_str(),
            Some(digest.as_str()),
            "资产与 manifest 的哈希不一致：重跑 scripts/export-phrases.py"
        );
        assert_eq!(manifest["bytes"].as_u64(), Some(ASSET.len() as u64));
        assert_eq!(manifest["entries"].as_u64(), Some(dict().len() as u64));
        assert_eq!(
            manifest["syllables"].as_u64(),
            Some(dict().syllables() as u64)
        );
        assert_eq!(manifest["magic"].as_str(), Some("PYPHRS\u{1}\u{0}"));
    }

    #[test]
    fn entries_are_sorted() {
        let d = dict();
        assert!(d.entries.windows(2).all(|w| w[0].phrase < w[1].phrase));
    }

    #[test]
    fn known_phrase_readings() {
        assert_eq!(phrase("国药"), vec!["guó", "yào"]);
        assert_eq!(phrase("银行"), vec!["yín", "háng"], "行 在 银行 读 háng");
        assert_eq!(phrase("行长"), vec!["háng", "zhǎng"]);
        assert_eq!(phrase("一致"), vec!["yí", "zhì"], "一 的变调烘焙在词条里");
        assert_eq!(phrase("不客气"), vec!["bú", "kè", "qì"]);
        assert_eq!(phrase("佛山"), vec!["fó", "shān"], "佛 在 佛山 读 fó");
    }

    #[test]
    fn segmentation_is_max_forward_match() {
        assert_eq!(cut_str("国药一致"), vec!["国药", "一致"]);
        assert_eq!(cut_str("银行行长"), vec!["银行", "行长"]);
        assert_eq!(cut_str("佛山市"), vec!["佛山市"]);
        assert_eq!(cut_str("中国人"), vec!["中国人"]);
    }

    #[test]
    fn strict_mode_falls_back_to_single_chars() {
        let got = cut_str("龘龘");
        assert_eq!(got, vec!["龘", "龘"]);

        assert_eq!(cut_str("龘"), vec!["龘"]);
    }

    #[test]
    fn prefix_set_semantics() {
        let d = dict();
        assert!(d.is_prefix("国药"), "国药 是词条");
        assert!(d.is_prefix("国"), "单字也是前缀");
        assert!(!d.is_prefix("国药一"), "比词条更长，且没有任何词以它开头");
        assert!(
            !d.is_prefix("国药一致"),
            "一致 是独立词条，不存在以 国药一致 开头的词"
        );
        assert!(!d.is_prefix("龘"), "非词典字");
        assert!(
            !d.is_prefix(""),
            "空前缀不在前缀集内（Python 同样为 false）"
        );
    }

    #[test]
    fn empty_and_repeated_input() {
        assert!(cut_str("").is_empty());
        let r = cut_str("好好好好");
        assert_eq!(
            r.iter().map(|w| w.chars().count()).sum::<usize>(),
            4,
            "应完整覆盖输入"
        );
    }
}
