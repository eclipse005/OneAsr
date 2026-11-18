use encoding_rs::{GB18030, UTF_16BE, UTF_16LE};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    Utf8,

    Utf8Bom,

    Utf16Le,

    Utf16Be,

    Gb18030,
}

impl TextEncoding {
    pub fn id(self) -> &'static str {
        match self {
            Self::Utf8 => "utf-8",
            Self::Utf8Bom => "utf-8-bom",
            Self::Utf16Le => "utf-16le",
            Self::Utf16Be => "utf-16be",
            Self::Gb18030 => "gb18030",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 | Self::Utf8Bom => "UTF-8",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Gb18030 => "GB18030",
        }
    }

    pub fn is_utf8(self) -> bool {
        matches!(self, Self::Utf8 | Self::Utf8Bom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedText {
    pub text: String,
    pub encoding: TextEncoding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    Utf32,

    NotText,

    Unknown,
}

const UTF8_BOM: &[u8] = b"\xef\xbb\xbf";
const UTF32_LE_BOM: &[u8] = b"\xff\xfe\x00\x00";
const UTF32_BE_BOM: &[u8] = b"\x00\x00\xfe\xff";
const UTF16_LE_BOM: &[u8] = b"\xff\xfe";
const UTF16_BE_BOM: &[u8] = b"\xfe\xff";

pub fn decode(bytes: &[u8]) -> Result<DecodedText, DecodeError> {
    if bytes.starts_with(UTF32_LE_BOM) || bytes.starts_with(UTF32_BE_BOM) {
        return Err(DecodeError::Utf32);
    }
    if let Some(body) = bytes.strip_prefix(UTF8_BOM) {
        return match std::str::from_utf8(body) {
            Ok(text) => Ok(DecodedText {
                text: text.to_string(),
                encoding: TextEncoding::Utf8Bom,
            }),
            Err(_) => Err(DecodeError::Unknown),
        };
    }
    if let Some(body) = bytes.strip_prefix(UTF16_LE_BOM) {
        return decode_utf16(UTF_16LE, body, TextEncoding::Utf16Le);
    }
    if let Some(body) = bytes.strip_prefix(UTF16_BE_BOM) {
        return decode_utf16(UTF_16BE, body, TextEncoding::Utf16Be);
    }

    if bytes.contains(&0) {
        return Err(DecodeError::NotText);
    }

    match std::str::from_utf8(bytes) {
        Ok(text) => {
            return Ok(DecodedText {
                text: text.to_string(),
                encoding: TextEncoding::Utf8,
            });
        }
        Err(e) if e.error_len().is_none() => return Err(DecodeError::Unknown),
        Err(_) => {}
    }

    let (text, had_errors) = GB18030.decode_without_bom_handling(bytes);
    if had_errors {
        return Err(DecodeError::Unknown);
    }
    Ok(DecodedText {
        text: text.into_owned(),
        encoding: TextEncoding::Gb18030,
    })
}

fn decode_utf16(
    encoding: &'static encoding_rs::Encoding,
    body: &[u8],
    id: TextEncoding,
) -> Result<DecodedText, DecodeError> {
    let (text, had_errors) = encoding.decode_without_bom_handling(body);
    if had_errors {
        return Err(DecodeError::Unknown);
    }
    Ok(DecodedText {
        text: text.into_owned(),
        encoding: id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GBK_LINE: &[u8] = &[
        0xbd, 0xf1, 0xcc, 0xec, 0xce, 0xd2, 0xc3, 0xc7, 0xc1, 0xc4, 0xd2, 0xbb, 0xc1, 0xc4, 0xd7,
        0xd6, 0xc4, 0xbb, 0xa1, 0xa3,
    ];
    const GBK_LINE_TEXT: &str = "今天我们聊一聊字幕。";

    fn utf16le(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()
    }

    fn utf16be(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(|u| u.to_be_bytes()).collect()
    }

    #[test]
    fn gbk_bytes_decode_to_readable_chinese() {
        let d = decode(GBK_LINE).expect("GBK must decode");
        assert_eq!(d.text, GBK_LINE_TEXT);
        assert_eq!(d.encoding, TextEncoding::Gb18030);
        assert!(!d.text.contains('\u{fffd}'), "no replacement chars: {d:?}");
    }

    #[test]
    fn plain_ascii_is_utf8_not_gb18030() {
        let d = decode(b"hello\nworld\n").expect("ascii is utf-8");
        assert_eq!(d.encoding, TextEncoding::Utf8);
        assert_eq!(d.text, "hello\nworld\n");
    }

    #[test]
    fn utf8_with_and_without_bom_are_both_utf8() {
        let d = decode("第一行。".as_bytes()).expect("utf-8");
        assert_eq!(
            (d.text.as_str(), d.encoding),
            ("第一行。", TextEncoding::Utf8)
        );

        let mut with_bom = UTF8_BOM.to_vec();
        with_bom.extend_from_slice("第一行。".as_bytes());
        let d = decode(&with_bom).expect("utf-8 with bom");
        assert_eq!(
            (d.text.as_str(), d.encoding),
            ("第一行。", TextEncoding::Utf8Bom),
            "BOM 必须在字节层就吃掉，不能留成 U+FEFF"
        );
    }

    #[test]
    fn utf16_with_bom_decodes_even_though_utf8_is_impossible() {
        let mut le = UTF16_LE_BOM.to_vec();
        le.extend_from_slice(&utf16le(GBK_LINE_TEXT));
        let d = decode(&le).expect("utf-16le");
        assert_eq!(d.text, GBK_LINE_TEXT);
        assert_eq!(d.encoding, TextEncoding::Utf16Le);

        let mut be = UTF16_BE_BOM.to_vec();
        be.extend_from_slice(&utf16be(GBK_LINE_TEXT));
        let d = decode(&be).expect("utf-16be");
        assert_eq!(d.text, GBK_LINE_TEXT);
        assert_eq!(d.encoding, TextEncoding::Utf16Be);
    }

    #[test]
    fn utf16_without_bom_is_rejected_not_guessed() {
        assert_eq!(decode(&utf16le("第一行。")), Err(DecodeError::NotText));
        assert_eq!(decode(&utf16be("第一行。")), Err(DecodeError::NotText));
    }

    #[test]
    fn nul_bytes_mean_it_is_not_a_text_file() {
        assert_eq!(decode(b"PK\x03\x04\x00\x00junk"), Err(DecodeError::NotText));
    }

    #[test]
    fn utf32_is_refused_instead_of_read_as_utf16() {
        let mut le = UTF32_LE_BOM.to_vec();
        le.extend("第一行。".chars().flat_map(|c| (c as u32).to_le_bytes()));
        assert_eq!(decode(&le), Err(DecodeError::Utf32));

        let mut be = UTF32_BE_BOM.to_vec();
        be.extend("第一行。".chars().flat_map(|c| (c as u32).to_be_bytes()));
        assert_eq!(decode(&be), Err(DecodeError::Utf32));
    }

    #[test]
    fn bytes_that_are_neither_utf8_nor_gb18030_fail() {
        assert_eq!(decode(&[0xff, 0xff, 0xff]), Err(DecodeError::Unknown));

        let mut broken = UTF8_BOM.to_vec();
        broken.extend_from_slice(&[0xff, 0xff]);
        assert_eq!(decode(&broken), Err(DecodeError::Unknown));
    }

    #[test]
    fn a_truncated_utf16_file_is_an_error_not_half_garbage() {
        let mut bytes = UTF16_LE_BOM.to_vec();
        bytes.extend_from_slice(&utf16le(GBK_LINE_TEXT)[..9]);
        assert_eq!(decode(&bytes), Err(DecodeError::Unknown));
    }

    #[test]
    fn a_truncated_utf8_tail_is_refused_instead_of_reread_as_gbk() {
        let mut bytes = "今天我们聊一聊字幕这件事，以及它为什么重要。"
            .as_bytes()
            .to_vec();
        bytes.pop();
        assert_eq!(decode(&bytes), Err(DecodeError::Unknown));
    }

    #[test]
    fn an_empty_file_decodes_to_empty_text() {
        assert_eq!(
            decode(b"").map(|d| d.text),
            Ok(String::new()),
            "empty input is not an encoding error"
        );
    }

    #[test]
    fn sjis_is_a_documented_limitation_not_a_silent_failure() {
        let d = decode(&[0x82, 0xb1, 0x82, 0xea, 0x82, 0xcd]);
        assert_eq!(
            d.map(|d| d.encoding),
            Ok(TextEncoding::Gb18030),
            "能解但解错——所以这个结果必须被回显，不能静默"
        );
    }
}
