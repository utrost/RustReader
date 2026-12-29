//! XML files in publications may use UTF-8 or either byte order of UTF-16.
use crate::Result;

pub(crate) fn decode(bytes: Vec<u8>) -> Result<String> {
    let (data, little) = if let Some(data) = bytes.strip_prefix(&[0xff, 0xfe]) {
        (data, true)
    } else if let Some(data) = bytes.strip_prefix(&[0xfe, 0xff]) {
        (data, false)
    } else if bytes.starts_with(b"<\0") {
        (bytes.as_slice(), true)
    } else if bytes.starts_with(b"\0<") {
        (bytes.as_slice(), false)
    } else {
        return String::from_utf8(bytes).map_err(|_| "XML is not valid UTF-8 or UTF-16".into());
    };
    let pairs = data.chunks_exact(2);
    if !pairs.remainder().is_empty() {
        return Err("Truncated UTF-16 XML".into());
    }
    char::decode_utf16(pairs.map(|pair| {
        let bytes = [pair[0], pair[1]];
        if little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        }
    }))
    .collect::<std::result::Result<String, _>>()
    .map_err(|_| "Invalid UTF-16 XML".into())
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn both_utf16_byte_orders_with_and_without_bom() {
        let xml = "<title>Über 𐐷</title>";
        for little in [true, false] {
            for bom in [false, true] {
                let mut bytes = Vec::new();
                for word in bom.then_some(0xfeff).into_iter().chain(xml.encode_utf16()) {
                    bytes.extend(if little {
                        word.to_le_bytes()
                    } else {
                        word.to_be_bytes()
                    });
                }
                assert_eq!(decode(bytes).unwrap(), xml);
            }
        }
        let utf8 = decode(format!("\u{feff}{xml}").into_bytes()).unwrap();
        assert_eq!(
            roxmltree::Document::parse(&utf8)
                .unwrap()
                .root_element()
                .text(),
            Some("Über 𐐷")
        );
        assert!(decode(vec![0xff, 0xfe, 0x00, 0xd8]).is_err());
    }
}
