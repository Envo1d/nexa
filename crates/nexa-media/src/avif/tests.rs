use std::path::{Path, PathBuf};

use ravif::{Encoder, Img, RGBA8};

use super::{AvifError, container::Transform, *};

/// A 16x8 picture: red left half, blue right half.
fn write(directory: &Path, name: &str, alpha: u8) -> PathBuf {
    let pixels: Vec<RGBA8> = (0..16 * 8)
        .map(|index| {
            if index % 16 < 8 {
                RGBA8::new(255, 0, 0, alpha)
            } else {
                RGBA8::new(0, 0, 255, alpha)
            }
        })
        .collect();
    let encoded = Encoder::new()
        .with_quality(100.0)
        .with_alpha_quality(100.0)
        .with_speed(10)
        .encode_rgba(Img::new(pixels.as_slice(), 16, 8))
        .unwrap();

    let path = directory.join(name);
    std::fs::write(&path, encoded.avif_file).unwrap();
    path
}

fn close(actual: [u8; 4], expected: [u8; 4]) -> bool {
    actual
        .iter()
        .zip(expected)
        .all(|(&a, b)| a.abs_diff(b) <= 12)
}

#[test]
fn decodes_colours_and_dimensions_in_bgra_order() {
    let directory = tempfile::tempdir().unwrap();
    let path = write(directory.path(), "фото.AVIF", 255);

    assert!(is_avif(&path));
    assert_eq!(dimensions(&path).unwrap(), (16, 8));
    let image = decode_bgra(&path).unwrap();
    assert_eq!(image.dimensions(), (16, 8));
    let left = image.get_pixel(2, 4).0;
    let right = image.get_pixel(13, 4).0;
    assert!(close(left, [0, 0, 255, 255]), "{left:?}");
    assert!(close(right, [255, 0, 0, 255]), "{right:?}");
}

#[test]
fn keeps_alpha_and_shows_it_on_black_in_thumbnails() {
    let directory = tempfile::tempdir().unwrap();
    let path = write(directory.path(), "half.avif", 128);

    let alpha = decode_bgra(&path).unwrap().get_pixel(2, 4).0[3];
    assert!(alpha.abs_diff(128) <= 12, "{alpha}");
    let small = thumbnail(&path, 8).unwrap();
    assert_eq!(small.dimensions(), (8, 4));
    let red = small.get_pixel(1, 2).0;
    assert!(red[0].abs_diff(128) <= 20 && red[2] <= 20, "{red:?}");
}

#[test]
fn rejects_damaged_files() {
    let directory = tempfile::tempdir().unwrap();
    let valid = std::fs::read(write(directory.path(), "valid.avif", 255)).unwrap();

    let path = directory.path().join("damaged.avif");
    for bytes in [&b""[..], b"not an image", &valid[..valid.len() / 2]] {
        std::fs::write(&path, bytes).unwrap();
        assert!(decode_bgra(&path).is_err());
        assert!(dimensions(&path).is_err());
    }
    assert!(matches!(
        decode_bgra(&directory.path().join("missing.avif")),
        Err(AvifError::File(_))
    ));
}

#[test]
fn applies_rotation_and_mirroring() {
    let image = RgbaImage::from_fn(2, 1, |x, _| image::Rgba([x as u8, 0, 0, 255]));

    let turned = transformed(image.clone(), &Transform::Rotate(1));
    assert_eq!(turned.dimensions(), (1, 2));
    // Anticlockwise: the right pixel ends up on top.
    assert_eq!(turned.get_pixel(0, 0).0[0], 1);
    let mirrored = transformed(image, &Transform::Mirror(1));
    assert_eq!(mirrored.get_pixel(0, 0).0[0], 1);
}

#[test]
fn reads_primary_item_transforms() {
    fn boxed(kind: &str, body: &[u8]) -> Vec<u8> {
        let mut bytes = (body.len() as u32 + 8).to_be_bytes().to_vec();
        bytes.extend_from_slice(kind.as_bytes());
        bytes.extend_from_slice(body);
        bytes
    }
    let pitm = boxed("pitm", &[0, 0, 0, 0, 0, 1]);
    let ipco = boxed("ipco", &[boxed("irot", &[3]), boxed("imir", &[1])].concat());
    // One entry: item 1 with two essential properties.
    let ipma = boxed("ipma", &[0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 2, 0x81, 0x82]);
    let iprp = boxed("iprp", &[ipco, ipma].concat());
    let meta = boxed("meta", &[vec![0; 4], pitm, iprp].concat());

    let found = container::properties(&meta);

    assert_eq!(
        found.transforms,
        [Transform::Rotate(3), Transform::Mirror(1)]
    );
}
