#![forbid(unsafe_code)]

use place_reader::{Limits, base64, compression};

#[test]
fn lz4_fixture_round_trip() {
    let expected = include_bytes!("fixtures/lz4.raw");
    assert_eq!(
        compression::lz4(
            include_bytes!("fixtures/lz4.block"),
            expected.len(),
            &Limits::default()
        )
        .unwrap(),
        expected
    );
}

#[test]
fn zstd_system_fixtures_round_trip() {
    let expected = include_bytes!("fixtures/entropy.raw");
    for encoded in [
        include_bytes!("fixtures/entropy-1.zst").as_slice(),
        include_bytes!("fixtures/entropy-3.zst"),
        include_bytes!("fixtures/entropy-19.zst"),
    ] {
        assert_eq!(
            compression::zstd(encoded, expected.len(), &Limits::default()).unwrap(),
            expected
        );
    }
}

#[test]
fn zstd_multiple_blocks() {
    let source = include_bytes!("fixtures/entropy.raw");
    let expected: Vec<u8> = (0..250_000)
        .map(|i| {
            if i % 113 == 0 {
                (i % 256) as u8
            } else {
                source[i % source.len()]
            }
        })
        .collect();
    assert_eq!(
        compression::zstd(
            include_bytes!("fixtures/multiblock.zst"),
            expected.len(),
            &Limits::default()
        )
        .unwrap(),
        expected
    );
}

#[test]
fn lz4_truncated_corrupted_and_oversized() {
    let encoded = include_bytes!("fixtures/lz4.block");
    for end in 0..encoded.len() {
        assert!(compression::lz4(&encoded[..end], 23, &Limits::default()).is_err());
    }
    assert!(compression::lz4(encoded, 22, &Limits::default()).is_err());
    assert!(compression::lz4(&[0, 0, 0], 10, &Limits::default()).is_err());
    assert!(compression::lz4(&[0, 1, 0], 10, &Limits::default()).is_err());
    assert!(compression::lz4(&[0xf0, 255], 100, &Limits::default()).is_err());
}

#[test]
fn zstd_truncated_corrupted_and_oversized() {
    let encoded = include_bytes!("fixtures/entropy-3.zst");
    for end in 0..encoded.len() {
        assert!(compression::zstd(&encoded[..end], 16000, &Limits::default()).is_err());
    }
    let mut corrupt = encoded.to_vec();
    *corrupt.last_mut().unwrap() ^= 1;
    assert_eq!(
        compression::zstd(&corrupt, 16000, &Limits::default())
            .unwrap_err()
            .0,
        "zstd content checksum mismatch"
    );
    assert!(compression::zstd(encoded, 15999, &Limits::default()).is_err());
}

#[test]
fn zstd_window_dictionaries_and_skippable_frames_refused() {
    let limits = Limits {
        max_chunk_bytes: 1024,
        ..Limits::default()
    };
    assert_eq!(
        compression::zstd(&[0x28, 0xb5, 0x2f, 0xfd, 0, 8], 0, &limits)
            .unwrap_err()
            .0,
        "zstd window limit exceeded"
    );
    assert_eq!(
        compression::zstd(&[0x28, 0xb5, 0x2f, 0xfd, 1], 0, &limits)
            .unwrap_err()
            .0,
        "zstd dictionaries are forbidden"
    );
    assert_eq!(
        compression::zstd(&[0x50, 0x2a, 0x4d, 0x18], 0, &limits)
            .unwrap_err()
            .0,
        "zstd skippable frames are forbidden"
    );
}

#[test]
fn zstd_raw_and_rle_blocks() {
    let raw = [0x28, 0xb5, 0x2f, 0xfd, 0x20, 3, 25, 0, 0, b'a', b'b', b'c'];
    let rle = [0x28, 0xb5, 0x2f, 0xfd, 0x20, 3, 27, 0, 0, b'x'];
    assert_eq!(
        compression::zstd(&raw, 3, &Limits::default()).unwrap(),
        b"abc"
    );
    assert_eq!(
        compression::zstd(&rle, 3, &Limits::default()).unwrap(),
        b"xxx"
    );
}

#[test]
fn base64_padding_characters_and_limits() {
    for (encoded, expected) in [("", ""), ("Zg==", "f"), ("Zm8=", "fo"), (" Zm9v\n", "foo")] {
        assert_eq!(
            base64::decode(encoded.as_bytes(), &Limits::default()).unwrap(),
            expected.as_bytes()
        );
    }
    for encoded in ["A", "Zg=", "Zh==", "Zm9=", "=AAA", "Zg==A", "Zg$=", "Zg=A"] {
        assert!(base64::decode(encoded.as_bytes(), &Limits::default()).is_err());
    }
    assert!(
        base64::decode(
            b"Zm9v",
            &Limits {
                max_string_bytes: 2,
                ..Limits::default()
            }
        )
        .is_err()
    );
}

#[test]
fn zstd_explicit_entropy_modes() {
    for (bytes, expected) in [
        (
            include_bytes!("fixtures/rle-repeat.zst").as_slice(),
            b"abcabcdefdef".as_slice(),
        ),
        (include_bytes!("fixtures/fse-table.zst"), b"abcdefghefg"),
        (
            include_bytes!("fixtures/huffman-direct.zst"),
            &[0, 1, 4, 5, 0, 1, 4, 5, 0, 0, 1, 1, 4, 4, 5, 5],
        ),
        (include_bytes!("fixtures/predefined.zst"), b"abcdefghefg"),
        (
            include_bytes!("fixtures/offsets.zst"),
            include_bytes!("fixtures/offsets.raw"),
        ),
    ] {
        assert_eq!(
            compression::zstd(bytes, expected.len(), &Limits::default()).unwrap(),
            expected
        );
    }
}

#[test]
fn zstd_back_reference_before_start() {
    assert_eq!(
        compression::zstd(
            include_bytes!("fixtures/before-start.zst"),
            3,
            &Limits::default()
        )
        .unwrap_err()
        .0,
        "back-reference before output start"
    );
}

#[test]
fn base64_unicode_whitespace() {
    assert_eq!(
        base64::decode("Zg\u{a0}==".as_bytes(), &Limits::default()).unwrap(),
        b"f"
    );
}
