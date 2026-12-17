//! The decoded images a renderer keeps between labels.

use std::collections::VecDeque;
use std::sync::Arc;

use image::RgbaImage;

/// Most images kept.
const MAX_IMAGES: usize = 32;
/// Most bytes of decoded pixels kept: one 16-megapixel photo.
const MAX_BYTES: usize = 64 << 20;

/// SHA-256 of an asset's base64 text. Asset keys will not do: a file may use any key, so two
/// documents can have different images under the same one.
pub(crate) type Key = [u8; 32];

/// Least recently used images go first once there are too many or they take too many bytes.
#[derive(Debug, Default)]
pub(crate) struct ImageCache {
    /// Most recently used last.
    images: VecDeque<(Key, Arc<RgbaImage>)>,
    bytes: usize,
}

impl ImageCache {
    pub fn get(&mut self, key: &Key) -> Option<Arc<RgbaImage>> {
        let i = self.images.iter().position(|(k, _)| k == key)?;
        let hit = self.images.remove(i)?;
        let img = hit.1.clone();
        self.images.push_back(hit);
        Some(img)
    }

    /// Keep `img`, unless it alone is over the byte limit.
    pub fn insert(&mut self, key: Key, img: &Arc<RgbaImage>) {
        let size = img.as_raw().len();
        if size > MAX_BYTES || self.get(&key).is_some() {
            return;
        }
        self.bytes += size;
        self.images.push_back((key, img.clone()));
        while self.images.len() > MAX_IMAGES || self.bytes > MAX_BYTES {
            let Some((_, old)) = self.images.pop_front() else {
                break;
            };
            self.bytes -= old.as_raw().len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(w: u32, h: u32) -> Arc<RgbaImage> {
        Arc::new(RgbaImage::new(w, h))
    }

    fn key(i: u8) -> Key {
        [i; 32]
    }

    #[test]
    fn the_count_is_bounded_and_the_least_used_goes_first() {
        let mut c = ImageCache::default();
        for i in 0..MAX_IMAGES as u8 {
            c.insert(key(i), &image(1, 1));
        }
        assert!(c.get(&key(0)).is_some());
        c.insert(key(200), &image(1, 1));
        assert_eq!(c.images.len(), MAX_IMAGES);
        assert!(c.get(&key(0)).is_some(), "used last");
        assert!(c.get(&key(1)).is_none(), "used longest ago");
        assert_eq!(c.bytes, MAX_IMAGES * 4);
    }

    #[test]
    fn the_bytes_are_bounded() {
        let mut c = ImageCache::default();
        // 24 MiB each: two fit.
        for i in 0..5 {
            c.insert(key(i), &image(3072, 2048));
            assert!(c.bytes <= MAX_BYTES);
        }
        assert_eq!(c.images.len(), 2);
        assert!(c.get(&key(4)).is_some() && c.get(&key(3)).is_some());
        // Too large to keep, and it does not push the others out.
        c.insert(key(9), &image(4096, 4097));
        assert!(c.get(&key(9)).is_none());
        assert_eq!((c.images.len(), c.bytes), (2, 48 << 20));
        // The same image again is not counted twice.
        c.insert(key(4), &image(3072, 2048));
        assert_eq!((c.images.len(), c.bytes), (2, 48 << 20));
    }
}
