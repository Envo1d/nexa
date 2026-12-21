//! Image sources for original media files. GPUI's own loader cannot decode
//! AVIF, so those files go through [`nexa_media::avif`].

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{App, Asset, ImageCacheError, ImageSource, RenderImage};
use image::Frame;

enum AvifAsset {}

impl Asset for AvifAsset {
    type Source = PathBuf;
    type Output = Result<Arc<RenderImage>, ImageCacheError>;

    fn load(
        path: Self::Source,
        _: &mut App,
    ) -> impl Future<Output = Self::Output> + Send + 'static {
        // Runs on a background thread; the future must not borrow the app.
        decode(path)
    }
}

async fn decode(path: PathBuf) -> Result<Arc<RenderImage>, ImageCacheError> {
    match nexa_media::avif::decode_bgra(&path) {
        Ok(image) => Ok(Arc::new(RenderImage::new(vec![Frame::new(image)]))),
        Err(error) => {
            tracing::warn!(
                operation = "avif_decode",
                reason = %error,
                "AVIF image could not be decoded"
            );
            Err(ImageCacheError::Asset(error.to_string().into()))
        }
    }
}

/// The source to give `img(...)` for an original image file.
pub(crate) fn source(path: impl Into<PathBuf>) -> ImageSource {
    let path = path.into();
    if !nexa_media::avif::is_avif(&path) {
        return path.into();
    }

    ImageSource::Custom(Arc::new(move |window, cx| {
        window.use_asset::<AvifAsset>(&path, cx)
    }))
}

/// Drops a cached decode, so that the next use reads the file again.
pub(crate) fn forget(path: &Path, cx: &mut App) {
    let path = path.to_path_buf();
    if nexa_media::avif::is_avif(&path) {
        cx.remove_asset::<AvifAsset>(&path);
    } else {
        ImageSource::from(path).remove_asset(cx);
    }
}
