//! The CRC-32 (IEEE 802.3, reflected) that PNG puts after every chunk and a
//! zip keeps for every file: one table, fed whole or in pieces.

const TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
};

/// A CRC-32 fed piece by piece, as a file is read.
#[derive(Debug, Clone, Copy)]
pub struct Crc32(u32);

impl Default for Crc32 {
    fn default() -> Self {
        Self(0xFFFF_FFFF)
    }
}

impl Crc32 {
    pub fn update(&mut self, bytes: &[u8]) {
        let mut c = self.0;
        for &b in bytes {
            c = TABLE[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
        }
        self.0 = c;
    }

    /// The CRC of everything fed so far.
    pub fn value(self) -> u32 {
        self.0 ^ 0xFFFF_FFFF
    }
}

/// The CRC-32 of `parts`, one after another.
pub fn of(parts: &[&[u8]]) -> u32 {
    let mut crc = Crc32::default();
    for part in parts {
        crc.update(part);
    }
    crc.value()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(of(&[b"123456789"]), 0xCBF4_3926);
        assert_eq!(of(&[b"1234", b"56789"]), 0xCBF4_3926);
        assert_eq!(of(&[b"IEND"]), 0xAE42_6082);
        assert_eq!(of(&[]), 0);
        let mut fed = Crc32::default();
        for b in b"123456789" {
            fed.update(&[*b]);
        }
        assert_eq!(fed.value(), 0xCBF4_3926);
    }
}
