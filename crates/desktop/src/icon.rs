//! nori's window icon (Wayland takes it from the .desktop file only).

/// The icon at full size (rounded square on its padding).
pub const PNG: &[u8] = include_bytes!("../../../docs/brand/nori-desktop.png");

/// The side of [`rgba`], pixels.
pub const SIDE: u32 = 256;

/// The icon as straight RGBA rows, [`SIDE`] across.
pub fn rgba() -> Option<Vec<u8>> {
    nori_covers::decode::Decoder::new()
        .decode(
            PNG,
            SIDE as usize,
            SIDE as usize,
            nori_covers::Alpha::Straight,
        )
        .ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_decodes_at_its_size() {
        let px = super::rgba().unwrap();
        assert_eq!(px.len(), (super::SIDE * super::SIDE * 4) as usize);
        assert!(
            px.chunks(4).any(|p| p[3] == 0) && px.chunks(4).any(|p| p[3] == 255),
            "the padding stays clear around the square"
        );
    }
}
