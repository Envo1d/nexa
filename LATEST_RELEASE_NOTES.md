## Highlights

Nexa can now use FFmpeg to play H.264 and HEVC videos, and the video engine was updated.

- **Optional FFmpeg decoder:** on first start Nexa offers to download it, and you can also install it later in Settings > Data > Video.
- **Better video decoding:** the updated video engine handles more H.264 files and seeks more accurately.

## Added

- Settings > Data > Video shows the state of the FFmpeg decoder (not installed, installed, or found on the system) with download progress, Cancel and Retry.
- A one-time offer to install the decoder appears on first start. If you ignore it, Nexa does not ask again.
- If a compatible FFmpeg 9.1 shared build is already on your system `PATH`, Nexa uses it and shows "Found on the system". Nothing is downloaded in that case.

## Fixed

- H.264 videos above level 5.2 can now be decoded in software instead of failing to play.
- Seeking in MP4 videos lands more accurately: the engine now chooses the right keyframe and skips non-reference frames before the target position.

## Changed

- The video engine (cadence) was updated. Video frames are uploaded to the GPU once per frame instead of on every refresh, and Media Foundation buffers are reused.

## Notes

- The decoder is optional and is not bundled with Nexa. It is downloaded only after you agree, from a checksum-verified FFmpeg build licensed under the LGPL (https://ffmpeg.org/legal.html). Without it, videos play with the platform decoders as before.
- Installed copies update through the usual feed. Your settings, catalog and data carry over unchanged.
