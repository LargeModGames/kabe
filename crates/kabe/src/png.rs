//! A PNG writer for the still picture of a wallpaper. It does not compress.

/// The bytes of a PNG file for `rgba`: four bytes a pixel, rows from the top, alpha dropped.
#[must_use]
pub fn encode(size: [u32; 2], rgba: &[u8]) -> Vec<u8> {
    let [width, height] = size;
    let mut rows = Vec::with_capacity((1 + width as usize * 3) * height as usize);
    for row in rgba.chunks_exact(width as usize * 4) {
        // Each row starts with its filter type: 0 for none.
        rows.push(0);
        for pixel in row.as_chunks::<4>().0 {
            rows.extend_from_slice(&pixel[..3]);
        }
    }
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    // 8 bits for each of red, green and blue (colour type 2), no interlace.
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &stored(&rows));
    chunk(&mut png, b"IEND", &[]);
    png
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    png.extend_from_slice(&(body.len() as u32).to_be_bytes());
    let start = png.len();
    png.extend_from_slice(kind);
    png.extend_from_slice(body);
    let crc = crc32(&png[start..]);
    png.extend_from_slice(&crc.to_be_bytes());
}

/// A zlib stream that holds `data` in stored blocks.
fn stored(data: &[u8]) -> Vec<u8> {
    let mut stream = vec![0x78, 0x01];
    let mut blocks = data.chunks(0xFFFF).peekable();
    while let Some(block) = blocks.next() {
        let len = block.len() as u16;
        stream.push(u8::from(blocks.peek().is_none()));
        stream.extend_from_slice(&len.to_le_bytes());
        stream.extend_from_slice(&(!len).to_le_bytes());
        stream.extend_from_slice(block);
    }
    stream.extend_from_slice(&adler32(data).to_be_bytes());
    stream
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // After 5552 bytes the sums must be reduced, or they can overflow.
    for part in data.chunks(5552) {
        for &byte in part {
            a += u32::from(byte);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_sums_give_their_known_answers() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(adler32(&[255; 6000]), 0xA497_59EA);
    }

    #[test]
    fn a_small_picture_has_the_bytes_of_a_known_file() {
        let png = encode([2, 1], &[255, 0, 0, 255, 0, 128, 255, 7]);
        let expected = [
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1,
            8, 2, 0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 18, 73, 68, 65, 84, 120, 1, 1, 7, 0, 248,
            255, 0, 255, 0, 0, 0, 128, 255, 8, 0, 2, 127, 213, 112, 110, 170, 0, 0, 0, 0, 73, 69,
            78, 68, 174, 66, 96, 130,
        ];
        assert_eq!(png, expected);
    }

    #[test]
    fn a_large_picture_is_split_into_blocks_of_at_most_65535_bytes() {
        let size = [200, 150];
        let rows = (1 + 200 * 3) * 150;
        let png = encode(size, &vec![9; 200 * 150 * 4]);
        // Signature, IHDR, IDAT with the zlib header, two blocks of 5 bytes each and the check
        // sum, and IEND.
        assert_eq!(png.len(), 8 + 25 + (12 + 2 + 2 * 5 + rows + 4) + 12);
        assert_eq!(&png[41..43], &[0x78, 0x01]);
        assert_eq!(&png[43..48], &[0, 0xFF, 0xFF, 0, 0]);
    }
}
