//! H.264 encoding through libavcodec.
//!
//! One encoder module for every platform. The software path uses `OpenH264`
//! (`libopenh264`, BSD) so the build stays LGPL; hardware encoders plug into
//! the same `Encoder` API when their frame upload exists. Settings are chosen
//! for latency: no B-frames, no lookahead, low-delay flag, and in-band SPS/PPS
//! so a decoder can start on any keyframe.

use std::sync::Once;

use ffmpeg_next as ffmpeg;
use anyhow::{Context as _, bail};
use ffmpeg::codec::{self, Flags};
use ffmpeg::format::Pixel;
use ffmpeg::software::scaling;
use ffmpeg::{Dictionary, Packet, Rational, frame};

/// The bundled software encoder.
pub const SOFTWARE_ENCODER: &str = "libopenh264";

/// One BGRA frame handed to the encoder.
#[derive(Debug, Clone, Copy)]
pub struct Frame<'a> {
    pub width: u32,
    pub height: u32,
    /// Bytes per row in `bgra`, which may exceed `width * 4`.
    pub stride: u32,
    pub bgra: &'a [u8],
}

/// One encoded access unit in Annex-B form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoded {
    pub data: Vec<u8>,
    pub keyframe: bool,
}

/// A configured H.264 encoder.
pub struct Encoder {
    name: String,
    width: u32,
    height: u32,
    scaler: scaling::Context,
    inner: codec::encoder::video::Encoder,
    source: frame::Video,
    yuv: frame::Video,
    pts: i64,
}

impl Encoder {
    /// Open the software H.264 encoder.
    ///
    /// # Errors
    /// Fails when libavcodec lacks the encoder or cannot initialise it.
    pub fn open(width: u32, height: u32, fps: u32, bitrate: u64) -> anyhow::Result<Self> {
        init_ffmpeg();

        let codec = ffmpeg::encoder::find_by_name(SOFTWARE_ENCODER)
            .with_context(|| format!("{SOFTWARE_ENCODER} is not in this libavcodec"))?;
        let context = codec::context::Context::new_with_codec(codec);
        let mut video = context.encoder().video()?;

        video.set_width(width);
        video.set_height(height);
        video.set_format(Pixel::YUV420P);
        let rate = i32::try_from(fps).context("frame rate does not fit in i32")?;
        video.set_time_base(Rational::new(1, rate));
        video.set_frame_rate(Some(Rational::new(rate, 1)));
        // A keyframe every two seconds keeps a late viewer startable without a
        // full keyframe on every frame boundary.
        video.set_gop(fps.checked_mul(2).context("frame rate too large")?);
        video.set_max_b_frames(0);
        video.set_flags(Flags::LOW_DELAY);

        let mut options = Dictionary::new();
        options.set("profile", "constrained_baseline");
        options.set("rc_mode", "bitrate");
        options.set("allow_skip_frames", "0");
        options.set("loopfilter", "1");
        let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        options.set("threads", &threads.to_string());

        let bitrate = usize::try_from(bitrate).context("bitrate too large")?;
        let mut encoder = video.open_as_with(codec, options)?;
        encoder.set_bit_rate(bitrate);
        encoder.set_max_bit_rate(bitrate);
        encoder.set_tolerance(bitrate);

        let scaler = scaling::Context::get(
            Pixel::BGRA,
            width,
            height,
            Pixel::YUV420P,
            width,
            height,
            scaling::Flags::FAST_BILINEAR,
        )?;

        Ok(Self {
            name: codec.name().to_string(),
            width,
            height,
            scaler,
            inner: encoder,
            source: frame::Video::new(Pixel::BGRA, width, height),
            yuv: frame::Video::new(Pixel::YUV420P, width, height),
            pts: 0,
        })
    }

    /// The active encoder's libavcodec name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the next frame is still expected at the configured size.
    pub fn accepts(&self, width: u32, height: u32) -> bool {
        self.width == width && self.height == height
    }

    /// Encode one BGRA frame. May produce no packet while the encoder warms up.
    ///
    /// # Errors
    /// Fails when the frame size differs from the configured size or encoding
    /// fails.
    pub fn encode(&mut self, frame: Frame<'_>) -> anyhow::Result<Vec<Encoded>> {
        if !self.accepts(frame.width, frame.height) {
            bail!(
                "frame is {}x{}, encoder is {}x{}",
                frame.width,
                frame.height,
                self.width,
                self.height
            );
        }
        if frame.bgra.len() < frame.stride as usize * frame.height as usize {
            bail!("frame buffer is shorter than one row per line");
        }

        let row = (self.width * 4) as usize;
        let destination_stride = self.source.stride(0);
        let pixels = self.source.data_mut(0);
        for y in 0..self.height as usize {
            let start = y * frame.stride as usize;
            pixels[y * destination_stride..y * destination_stride + row]
                .copy_from_slice(&frame.bgra[start..start + row]);
        }

        self.scaler.run(&self.source, &mut self.yuv)?;
        self.yuv.set_pts(Some(self.pts));
        self.pts += 1;

        self.inner.send_frame(&self.yuv)?;
        let mut packet = Packet::empty();
        match self.inner.receive_packet(&mut packet) {
            Ok(()) => Ok(vec![to_encoded(&packet)]),
            Err(ffmpeg::Error::Other { errno }) if errno == ffmpeg::util::error::EAGAIN => {
                Ok(Vec::new())
            }
            Err(ffmpeg::Error::Eof) => Ok(Vec::new()),
            Err(error) => Err(error.into()),
        }
    }

    /// Return every packet still buffered by the encoder.
    ///
    /// # Errors
    /// Fails when the encoder cannot be drained.
    pub fn flush(&mut self) -> anyhow::Result<Vec<Encoded>> {
        self.inner.send_eof()?;
        let mut packets = Vec::new();
        loop {
            let mut packet = Packet::empty();
            match self.inner.receive_packet(&mut packet) {
                Ok(()) => packets.push(to_encoded(&packet)),
                Err(ffmpeg::Error::Eof) => break,
                Err(ffmpeg::Error::Other { errno }) if errno == ffmpeg::util::error::EAGAIN => {
                    break;
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(packets)
    }

    /// Force the next frame to be a keyframe where the encoder supports it.
    pub fn request_keyframe(&mut self) {
        // OpenH264 keys off the GOP; the packet loop treats the next IDR as the
        // recovery point. Encoders with a forced-IDR control implement it here.
    }
}

fn to_encoded(packet: &Packet) -> Encoded {
    Encoded {
        data: packet.data().map(<[u8]>::to_vec).unwrap_or_default(),
        keyframe: packet.is_key(),
    }
}

fn init_ffmpeg() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let _ = ffmpeg::init();
    });
}

/// Verify that a buffer starts with an H.264 start code.
pub fn is_annex_b(data: &[u8]) -> bool {
    data.starts_with(&[0, 0, 0, 1]) || data.starts_with(&[0, 0, 1])
}

/// The NAL unit type of the first NAL in an Annex-B buffer.
pub fn first_nal_type(data: &[u8]) -> Option<u8> {
    let offset = if data.starts_with(&[0, 0, 0, 1]) {
        4
    } else if data.starts_with(&[0, 0, 1]) {
        3
    } else {
        return None;
    };
    data.get(offset).map(|byte| byte & 0x1F)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::cast_possible_truncation)]

    use super::*;

    fn pattern(width: u32, height: u32, phase: u32) -> Vec<u8> {
        let mut data = vec![0_u8; (width * height * 4) as usize];
        for y in 0..height {
            for x in 0..width {
                let index = ((y * width + x) * 4) as usize;
                data[index] = ((x + phase) % 256) as u8;
                data[index + 1] = ((y * 2) % 256) as u8;
                data[index + 2] = ((x ^ y) % 256) as u8;
                data[index + 3] = 255;
            }
        }
        data
    }

    #[test]
    fn encodes_annex_b_access_units() {
        let mut encoder = Encoder::open(320, 180, 30, 1_000_000).unwrap();
        assert_eq!(encoder.name(), SOFTWARE_ENCODER);

        let mut packets = Vec::new();
        for phase in 0..30 {
            let data = pattern(320, 180, phase);
            packets.extend(
                encoder
                    .encode(Frame {
                        width: 320,
                        height: 180,
                        stride: 320 * 4,
                        bgra: &data,
                    })
                    .unwrap(),
            );
        }
        packets.extend(encoder.flush().unwrap());

        assert!(packets.len() >= 29, "only {} packets", packets.len());
        assert!(packets.iter().all(|packet| is_annex_b(&packet.data)));
        assert!(packets[0].keyframe, "first access unit must be a keyframe");
        assert_eq!(first_nal_type(&packets[0].data), Some(7), "SPS first");
        assert!(
            packets[1..].iter().any(|packet| !packet.keyframe),
            "expected inter frames after the keyframe"
        );
    }

    #[test]
    fn rejects_a_different_frame_size() {
        let mut encoder = Encoder::open(320, 180, 30, 1_000_000).unwrap();
        let data = pattern(160, 90, 0);
        let error = encoder
            .encode(Frame {
                width: 160,
                height: 90,
                stride: 160 * 4,
                bgra: &data,
            })
            .unwrap_err();
        assert!(error.to_string().contains("160x90"));
        assert!(!encoder.accepts(160, 90));
    }
}
