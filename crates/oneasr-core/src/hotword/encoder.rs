use std::collections::HashMap;

use crate::hotword::phoneme::Phoneme;

pub type Code = u32;

#[derive(Debug, Default)]
pub struct PhonemeEncoder {
    map: HashMap<Box<str>, Code>,
}

impl PhonemeEncoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn encode(&mut self, value: &str) -> Code {
        if let Some(&c) = self.map.get(value) {
            return c;
        }
        let code = self.map.len() as Code;
        self.map.insert(value.into(), code);
        code
    }

    pub fn encode_phonemes(&mut self, phonemes: &[Phoneme]) -> Vec<Code> {
        phonemes.iter().map(|p| self.encode(&p.value)).collect()
    }

    pub fn freeze(&self) -> EncoderView {
        EncoderView {
            map: self.map.clone(),
            num_symbols: self.map.len(),
        }
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct EncoderView {
    map: HashMap<Box<str>, Code>,
    num_symbols: usize,
}

impl EncoderView {
    pub fn num_symbols(&self) -> usize {
        self.num_symbols
    }

    pub fn encode(&self, value: &str, extras: &mut HashMap<Box<str>, Code>) -> Code {
        if let Some(&c) = self.map.get(value) {
            return c;
        }
        if let Some(&c) = extras.get(value) {
            return c;
        }
        let code = (self.num_symbols + extras.len()) as Code;
        extras.insert(value.into(), code);
        code
    }

    pub fn encode_phonemes(
        &self,
        phonemes: &[Phoneme],
        extras: &mut HashMap<Box<str>, Code>,
    ) -> Vec<Code> {
        phonemes
            .iter()
            .map(|p| self.encode(&p.value, extras))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotword::phoneme::{Lang, get_phoneme_info};

    #[test]
    fn codes_are_dense_and_stable() {
        let mut enc = PhonemeEncoder::new();
        assert_eq!(enc.encode("s"), 0);
        assert_eq!(enc.encode("a"), 1);
        assert_eq!(enc.encode("s"), 0, "重复注册返回同一编码");
        assert_eq!(enc.encode("1"), 2);
        assert_eq!(enc.len(), 3);
    }

    #[test]
    fn unknown_values_get_distinct_codes() {
        let mut enc = PhonemeEncoder::new();
        enc.encode("s");
        let view = enc.freeze();
        let mut extras = HashMap::new();
        assert_eq!(view.encode("s", &mut extras), 0);
        let a = view.encode("龘", &mut extras);
        let b = view.encode("龗", &mut extras);
        assert_ne!(a, b, "两个未知值不能共用编码，否则会互相误匹配");
        assert!(a >= view.num_symbols() as u32);
    }

    #[test]
    fn encodes_real_phonemes() {
        let seq = get_phoneme_info("撒贝宁", true);
        let mut enc = PhonemeEncoder::new();
        let codes = enc.encode_phonemes(&seq);
        assert_eq!(codes.len(), 9);
        assert_eq!(seq[0].lang, Lang::Zh);
    }
}
