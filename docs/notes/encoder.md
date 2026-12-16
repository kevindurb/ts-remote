# Encoder status and limits

## What works

`src/encode.rs` opens `libopenh264` through libavcodec, converts BGRA to
YUV 4:2:0 with `swscale`, and emits Annex-B access units. Settings:

- no B-frames (`max_b_frames = 0`) and `AV_CODEC_FLAG_LOW_DELAY`,
- a keyframe every two seconds, in-band SPS/PPS,
- bitrate mode, frame skipping disabled (so the target rate is approximate),
- `constrained_baseline` (ffprobe confirms Constrained Baseline despite the
  encoder warning about the profile id),
- one encoder instance per resolution; a size change must re-open it (4.7).

Measured on the development host (i5-3210M, 4 threads), release build,
1920×1080 at 30 fps, 4 Mbit/s:

- 300 frames encoded in 5.64 s wall and 5.59 s CPU: **53 fps**, about **0.56
  of one core**.
- Output: 300 frames, 5 I + 295 P, no B-frames, decodes correctly.
- Budget adopted for the software fallback: **sustain 1080p30 within one
  core**. The fallback has roughly 2× headroom.

A debug build reaches only 27 fps because the synthetic frame generator is
compiled unoptimised; that is not representative of capture + encode.

## Limits that need a decision

### Hardware encoding (4.2)

VAAPI H.264 encoding works on this GPU (`vainfo` reports EncSlice for
Constrained Baseline, Main and High), but `ffmpeg-next` 8.1 exposes **no
hardware frame API**: no `hw_frames_ctx`, no `av_hwframe_transfer_data`, no raw
`AVCodecContext` access. Feeding `h264_vaapi` is therefore impossible without
direct `ffmpeg-sys-next` FFI, and the workspace currently denies `unsafe_code`.

Options:

1. Add one audited `unsafe` module (VAAPI device + hw frames + upload) and
   relax the lint for that module only.
2. Replace `ffmpeg-next` with a binding that exposes hardware frames (a larger
   change).
3. Ship software-only v1, accepting that 1080p60 and maybe 1080p30 on slower
   CPUs are out of reach; update the specs accordingly.

### Intra-refresh (4.5)

`libopenh264` and `h264_vaapi` in FFmpeg 8.1 expose **no intra-refresh
option**; `libx264` has it but is GPL, which the build excludes. The encoder
therefore uses periodic IDR every two seconds, which the screen-stream spec
currently forbids ("intra-refresh instead of periodic full keyframes"). This is
a spec/design conflict, not an implementation bug.

The rest of 4.5 holds: no B-frames (verified with ffprobe), no lookahead, low
delay. Recovery after simulated packet loss is not verified; `request_keyframe`
is a no-op because libavcodec exposes no forced-IDR control through
ffmpeg-next, so a lost keyframe waits for the next GOP.

### Rate control

OpenH264 warns that bitrate mode without frame skipping cannot hit the target
rate. Frame skipping can be enabled, but then the encoder drops frames itself,
which interacts with the pipeline-level dropping planned for 4.6.
