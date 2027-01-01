//! Standard base64 with padding, for a screenshot's image content: rmcp takes it encoded and
//! doesn't export an encoder.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn encode(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let triple = chunk
            .iter()
            .enumerate()
            .fold(0u32, |triple, (index, &byte)| {
                triple | u32::from(byte) << (16 - 8 * index)
            });
        for index in 0..4 {
            if index <= chunk.len() {
                encoded.push(char::from(
                    ALPHABET[(triple >> (18 - 6 * index) & 0x3F) as usize],
                ));
            } else {
                encoded.push('=');
            }
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::encode;

    #[test]
    fn encodes_as_foundation_does() {
        for (bytes, expected) in [
            (&[][..], ""),
            (&[1, 2, 3], "AQID"),
            (&[0xFF, 0xD8, 0xFF, 0xD9], "/9j/2Q=="),
            (b"ab", "YWI="),
        ] {
            // When / Then the bytes are encoded, padded
            assert_eq!(encode(bytes), expected);
        }
    }
}
