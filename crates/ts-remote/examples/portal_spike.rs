//! Spike (task 1.4): combined Wayland `ScreenCast` + `RemoteDesktop` portal
//! session, then a `PipeWire` consumer and one absolute pointer move.
//!
//! The portal shows its consent dialog when the session starts; this example
//! prints how many dialogs the combined session produced and how the request
//! behaves. Run with:
//!
//! ```text
//! DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u)/bus \
//! XDG_RUNTIME_DIR=/run/user/$(id -u) \
//! timeout 120 cargo run --example portal_spike
//! ```

use std::os::fd::OwnedFd;
use std::rc::Rc;
use std::cell::RefCell;
use std::time::{Duration, Instant};

use ashpd::desktop::{CreateSessionOptions, PersistMode, Session};
use ashpd::desktop::remote_desktop::{
    DeviceType, NotifyPointerMotionAbsoluteOptions, RemoteDesktop, SelectDevicesOptions,
    StartOptions,
};
use ashpd::desktop::screencast::{
    CursorMode, OpenPipeWireRemoteOptions, Screencast, SelectSourcesOptions, SourceType, Stream,
};
use pipewire as pw;
use pw::spa;
use pw::spa::param::format::{MediaSubtype, MediaType};
use pw::spa::param::format_utils;
use pw::spa::param::video::VideoInfoRaw;

const FRAMES_TO_CAPTURE: u64 = 60;

struct Counters {
    frames: u64,
    mainloop: pw::main_loop::MainLoopRc,
    deadline: Instant,
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "portal_spike=info".into()),
        )
        .init();

    println!("requesting a combined ScreenCast + RemoteDesktop session");
    println!("the desktop will show a consent dialog; approve one monitor");

    let runtime = tokio::runtime::Runtime::new()?;
    let (screencast, remote_desktop, session, streams) = runtime.block_on(start_session())?;
    let stream = streams.first().cloned().expect("a screen cast stream");
    println!(
        "stream: node {} serial {:?} size {:?} position {:?}",
        stream.pipe_wire_node_id(),
        stream.pipewire_serial(),
        stream.size(),
        stream.position()
    );

    let fd = runtime.block_on(
        screencast.open_pipe_wire_remote(&session, OpenPipeWireRemoteOptions::default()),
    )?;
    println!("pipewire remote fd opened");

    let frames = consume_frames(fd, stream.pipe_wire_node_id(), stream.size())?;
    println!("captured {frames} frames over pipewire");

    let (width, height) = stream.size().unwrap_or((1920, 1080));
    println!(
        "moving the pointer to the centre of the screen ({}, {})",
        width / 2,
        height / 2
    );
    runtime.block_on(
        remote_desktop.notify_pointer_motion_absolute(
            &session,
            stream.pipe_wire_node_id(),
            f64::from(width) / 2.0,
            f64::from(height) / 2.0,
            NotifyPointerMotionAbsoluteOptions::default(),
        ),
    )?;
    println!("pointer move accepted by the portal");

    Ok(())
}

async fn start_session() -> anyhow::Result<(
    Screencast,
    RemoteDesktop,
    Session<RemoteDesktop>,
    Vec<Stream>,
)> {
    let screencast = Screencast::new().await?;
    let remote_desktop = RemoteDesktop::new().await?;
    let session = remote_desktop
        .create_session(CreateSessionOptions::default())
        .await?;

    remote_desktop
        .select_devices(
            &session,
            SelectDevicesOptions::default()
                .set_devices(DeviceType::KEYBOARD | DeviceType::POINTER),
        )
        .await?;

    screencast
        .select_sources(
            &session,
            SelectSourcesOptions::default()
                .set_cursor_mode(CursorMode::METADATA)
                .set_sources(SourceType::MONITOR)
                .set_multiple(false)
                .set_persist_mode(PersistMode::DoNot),
        )
        .await?;

    println!("start requested; waiting for consent");
    let request = tokio::time::timeout(
        Duration::from_secs(60),
        remote_desktop.start(&session, None, StartOptions::default()),
    )
    .await
    .map_err(|_| anyhow::anyhow!("no consent within 60 s: dialog unanswered or not shown"))??;
    let response = request.response()?;
    println!("consent granted: devices {:?}", response.devices());

    let streams = response.streams().to_vec();
    for stream in &streams {
        println!(
            "stream: node {} size {:?}",
            stream.pipe_wire_node_id(),
            stream.size()
        );
    }

    Ok((screencast, remote_desktop, session, streams))
}

fn consume_frames(
    fd: OwnedFd,
    node_id: u32,
    size: Option<(i32, i32)>,
) -> anyhow::Result<u64> {
    pw::init();

    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_fd_rc(fd, None)?;

    let mut props = pw::properties::properties! {
        *pw::keys::MEDIA_TYPE => "Video",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        *pw::keys::MEDIA_ROLE => "Screen",
    };
    props.insert(*pw::keys::TARGET_OBJECT, node_id.to_string());

    let stream = pw::stream::StreamBox::new(&core, "ts-remote-portal-spike", props)?;
    let counters = Rc::new(RefCell::new(Counters {
        frames: 0,
        mainloop: mainloop.clone(),
        deadline: Instant::now() + std::time::Duration::from_secs(20),
    }));

    let _listener = stream
        .add_local_listener_with_user_data(counters.clone())
        .state_changed(|_, _, old, new| {
            println!("pipewire stream state: {old:?} -> {new:?}");
        })
        .param_changed(|_, _, id, param| {
            let Some(param) = param else { return };
            if id != spa::param::ParamType::Format.as_raw() {
                return;
            }
            let Ok((media_type, media_subtype)) = format_utils::parse_format(param) else {
                return;
            };
            if media_type != MediaType::Video || media_subtype != MediaSubtype::Raw {
                return;
            }
            let mut info = VideoInfoRaw::default();
            if info.parse(param).is_ok() {
                println!(
                    "pipewire format: {}x{} {:?}",
                    info.size().width,
                    info.size().height,
                    info.format()
                );
            }
        })
        .process(|stream, counters| {
            loop {
                let Some(mut buffer) = stream.dequeue_buffer() else {
                    break;
                };
                let datas = buffer.datas_mut();
                let Some(data) = datas.first_mut() else {
                    continue;
                };
                let chunk = data.chunk();
                let mut counters = counters.borrow_mut();
                counters.frames += 1;
                if counters.frames == 1 {
                    println!(
                        "first buffer: {} bytes, stride {}, offset {}",
                        chunk.size(),
                        chunk.stride(),
                        chunk.offset()
                    );
                    if let Some(bytes) = data.data() {
                        println!(
                            "first pixels: {:02x} {:02x} {:02x} {:02x}",
                            bytes[0], bytes[1], bytes[2], bytes[3]
                        );
                    }
                }
                let done = counters.frames >= FRAMES_TO_CAPTURE
                    || Instant::now() > counters.deadline;
                if done {
                    counters.mainloop.quit();
                }
            }
        })
        .register()?;

    stream.connect(
        spa::utils::Direction::Input,
        None,
        pw::stream::StreamFlags::AUTOCONNECT
            | pw::stream::StreamFlags::MAP_BUFFERS
            | pw::stream::StreamFlags::RT_PROCESS,
        &mut [],
    )?;

    mainloop.run();

    let frames = counters.borrow().frames;
    if let Some((width, height)) = size {
        println!("expected screen size {width}x{height}");
    }
    Ok(frames)
}
