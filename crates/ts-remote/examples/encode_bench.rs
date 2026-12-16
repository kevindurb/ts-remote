//! Encode a synthetic 1080p stream and write Annex-B H.264 to a file.
//!
//! Usage: `encode_bench OUT WIDTH HEIGHT FPS SECONDS KBPS`
//! Prints the active encoder and the achieved encoding rate.

#![allow(clippy::cast_possible_truncation)]

use std::io::Write;
use std::time::Instant;

use ts_remote::encode::{Encoder, Frame};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.first().map_or("/tmp/opencode/bench.h264", String::as_str);
    let width: u32 = args.get(1).map_or(Ok(1920), |v| v.parse())?;
    let height: u32 = args.get(2).map_or(Ok(1080), |v| v.parse())?;
    let fps: u32 = args.get(3).map_or(Ok(30), |v| v.parse())?;
    let seconds: u32 = args.get(4).map_or(Ok(10), |v| v.parse())?;
    let kbps: u64 = args.get(5).map_or(Ok(4000), |v| v.parse())?;

    let frames = fps * seconds;
    let mut encoder = Encoder::open(width, height, fps, kbps * 1000)?;
    let mut pixels = vec![0_u8; (width * height * 4) as usize];
    let mut file = std::fs::File::create(out)?;
    let mut packets = 0_usize;
    let mut keyframes = 0_usize;
    let mut bytes = 0_usize;

    // Paint once, then move a small box each frame: this keeps the synthetic
    // source cheap, like a real capture buffer handed over by the compositor.
    paint(&mut pixels, width, height, 0, fps);
    let mut box_x = 0_u32;
    let box_size = width / 8;

    let started = Instant::now();
    for index in 0..frames {
        if index > 0 {
            box_x = (box_x + 7) % (width - box_size);
            move_box(&mut pixels, width, height, box_x, box_size);
        }
        let packets_out = encoder.encode(Frame {
            width,
            height,
            stride: width * 4,
            bgra: &pixels,
        })?;
        for packet in packets_out {
            packets += 1;
            keyframes += usize::from(packet.keyframe);
            bytes += packet.data.len();
            file.write_all(&packet.data)?;
        }
    }
    for packet in encoder.flush()? {
        packets += 1;
        keyframes += usize::from(packet.keyframe);
        bytes += packet.data.len();
        file.write_all(&packet.data)?;
    }
    let elapsed = started.elapsed();

    println!(
        "encoder={} frames={frames} packets={packets} keyframes={keyframes} bytes={bytes} \
         elapsed={:.2}s rate={:.1}fps",
        encoder.name(),
        elapsed.as_secs_f64(),
        f64::from(frames) / elapsed.as_secs_f64()
    );
    Ok(())
}

/// Clear the previous box band and draw the new one, touching few pixels.
fn move_box(pixels: &mut [u8], width: u32, height: u32, box_x: u32, box_size: u32) {
    let box_y = height / 2;
    for y in box_y..box_y + box_size {
        for x in box_x..box_x + box_size {
            let i = ((y * width + x) * 4) as usize;
            pixels[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
    }
    // Erase the band behind the box so it does not leave a trail.
    let tail = (box_x + width - (box_size + 7)) % (width - box_size);
    for y in box_y..box_y + box_size {
        for x in tail..tail + 7 {
            let i = ((y * width + x) * 4) as usize;
            pixels[i] = (x % 256) as u8;
            pixels[i + 1] = ((y * 2) % 256) as u8;
            pixels[i + 2] = ((x ^ y) % 256) as u8;
        }
    }
}

/// A moving gradient with a travelling box and a counter bar.
fn paint(pixels: &mut [u8], width: u32, height: u32, index: u32, fps: u32) {
    let phase = (index * 3) % 256;
    let box_size = width / 8;
    let box_x = (index * 7) % (width - box_size);
    let box_y = (height / 2) + ((index * 3) % (height / 3)) - (height / 6);
    let bar = ((index % fps) * width / fps) as usize;

    for y in 0..height {
        for x in 0..width {
            let i = ((y * width + x) * 4) as usize;
            let inside = x >= box_x && x < box_x + box_size && y >= box_y && y < box_y + box_size;
            let (r, g, b) = if inside {
                (255, 255, 255)
            } else if (y as usize) < 24 && (x as usize) < bar {
                (255, 200, 0)
            } else {
                (
                    ((x + phase) % 256) as u8,
                    ((y * 2) % 256) as u8,
                    ((x ^ y) % 256) as u8,
                )
            };
            pixels[i] = b;
            pixels[i + 1] = g;
            pixels[i + 2] = r;
            pixels[i + 3] = 255;
        }
    }
}
