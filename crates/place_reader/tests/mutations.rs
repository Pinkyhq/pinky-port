#![forbid(unsafe_code)]

use place_reader::{Limits, read};

#[test]
fn fifty_thousand_deterministic_fixture_mutations() {
    let fixtures = [
        include_bytes!("fixtures/all-values.rbxl").as_slice(),
        include_bytes!("fixtures/all-values-lz4.rbxl"),
        include_bytes!("fixtures/all-values-zstd.rbxl"),
        include_bytes!("fixtures/all-values.rbxlx"),
    ];
    let limits = Limits {
        max_file_bytes: 32_768,
        max_chunk_bytes: 65_536,
        max_total_decoded_bytes: 1_048_576,
        max_instances: 1024,
        max_classes: 256,
        max_depth: 64,
        max_string_bytes: 8192,
    };
    let mut state = 0x12345678u32;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize
    };
    for iteration in 0..50_000 {
        let fixture = fixtures[iteration % fixtures.len()];
        let mut bytes = fixture.to_vec();
        let at = random() % bytes.len();
        match (iteration / fixtures.len()) % 4 {
            0 => bytes[at] ^= 1 << (random() % 8),
            1 => bytes.truncate(at),
            2 => {
                let count = (random() % 32 + 1).min(bytes.len() - at);
                let segment = bytes[at..at + count].to_vec();
                bytes.splice(at..at, segment);
            }
            _ => {
                let other = fixtures[random() % fixtures.len()];
                let start = random() % other.len();
                let count = (random() % 32 + 1).min(other.len() - start);
                let end = (at + count).min(bytes.len());
                bytes.splice(at..end, other[start..start + count].iter().copied());
            }
        }
        if let Ok(tree) = read(&bytes, &limits) {
            assert!(tree.instances.len() <= limits.max_instances + 1);
            for item in tree.instances {
                assert!(item.name.len() <= limits.max_string_bytes);
                assert!(item.class.len() <= limits.max_string_bytes);
            }
        }
    }
}
