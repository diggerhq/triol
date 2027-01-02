//! Named unsupported features. In a guest the embedder reports each as
//! `T0 UNSUPPORTED <launch> <what>`; names match `[0-9a-z_]{1,32}`.

/// A feature the core does not implement. The string is the T0 `what` field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unsupported(pub &'static str);

pub const PERSPECTIVE: Unsupported = Unsupported("ca_perspective");
pub const SUBLAYER_TRANSFORM: Unsupported = Unsupported("ca_sublayer_transform");
pub const SHADOW: Unsupported = Unsupported("ca_shadow");
pub const CUMULATIVE: Unsupported = Unsupported("ca_cumulative");
pub const CALC_MODE: Unsupported = Unsupported("ca_calc_mode");
pub const GRADIENT_TYPE: Unsupported = Unsupported("ca_gradient_type");
pub const PATH_RASTER: Unsupported = Unsupported("ca_path_raster");
pub const TEXT_RASTER: Unsupported = Unsupported("ca_text_raster");

impl Unsupported {
    pub fn name(&self) -> &'static str {
        self.0
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_fit_t0() {
        for u in [
            super::PERSPECTIVE,
            super::SUBLAYER_TRANSFORM,
            super::SHADOW,
            super::CUMULATIVE,
            super::CALC_MODE,
            super::GRADIENT_TYPE,
            super::PATH_RASTER,
            super::TEXT_RASTER,
        ] {
            let n = u.name();
            assert!(!n.is_empty() && n.len() <= 32);
            assert!(n
                .bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'_'));
        }
    }
}
