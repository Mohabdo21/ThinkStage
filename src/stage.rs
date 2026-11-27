use std::{
    io::{self, Read},
    net::Shutdown,
    os::fd::AsFd,
    sync::Arc,
    time::Duration,
};

use gst::prelude::*;
use socket2::{Domain, Socket, Type};
use tokio::io::unix::AsyncFd;

use crate::Result;

const WIDTH: usize = 160;
const HEIGHT: usize = 90;
const ROW_BYTES: usize = WIDTH * 4;
const FRAME_TIMEOUT_MS: i32 = 2_000;

pub struct Stage {
    channel: Arc<AsyncFd<Socket>>,
}

impl Stage {
    pub async fn from_stdin() -> Result<Self> {
        let socket = Socket::from(io::stdin().as_fd().try_clone_to_owned()?);
        Self::connect(socket).await
    }

    async fn connect(socket: Socket) -> Result<Self> {
        if socket.domain()? != Domain::UNIX || socket.r#type()? != Type::SEQPACKET {
            return Err("--stage requires an inherited Unix SEQPACKET socket on stdin".into());
        }
        socket.peer_addr()?;
        socket.set_nonblocking(true)?;
        socket.set_send_buffer_size(64 * 1024)?;
        // SAFETY: Socket owns a stable descriptor; shutdown does not close or replace it.
        let channel =
            unsafe { AsyncFd::register_with_interest(socket, tokio::io::Interest::READABLE) }?;
        let stage = Self {
            channel: Arc::new(channel),
        };
        let mut packet = [0; 2];
        let count = tokio::time::timeout(Duration::from_secs(10), stage.receive(&mut packet))
            .await
            .map_err(|_| "guarded output did not become ready")??;
        if count != 1 || packet[0] != b'R' {
            return Err("guarded output readiness handshake failed".into());
        }
        Ok(stage)
    }

    async fn receive(&self, packet: &mut [u8]) -> io::Result<usize> {
        self.channel
            .async_io(tokio::io::Interest::READABLE, |mut socket| {
                socket.read(packet)
            })
            .await
    }

    pub async fn wait_for_disconnect(&self) -> Result<()> {
        match self.receive(&mut [0; 1]).await? {
            0 => Ok(()),
            _ => Err("unexpected message from guarded output".into()),
        }
    }

    pub fn revoke(&self) {
        let _ = self.channel.get_ref().shutdown(Shutdown::Both);
    }

    pub fn request_blank(&self) {
        let _ = self.channel.get_ref().shutdown(Shutdown::Write);
    }

    pub async fn confirm_blank(&self) -> Result<()> {
        let mut packet = [0; 2];
        match tokio::time::timeout(Duration::from_secs(2), self.receive(&mut packet)).await {
            Ok(Ok(1)) if packet[0] == b'B' => Ok(()),
            _ => Err(
                "guarded output did not confirm a black commit; it may have disconnected".into(),
            ),
        }
    }

    pub fn pipeline(&self, source: &gst::Element) -> Result<gst::Pipeline> {
        let watchdog = gst::ElementFactory::make("watchdog")
            .property("timeout", FRAME_TIMEOUT_MS)
            .build()?;
        let converter = gst::ElementFactory::make("videoconvert").build()?;
        let scaler = gst::ElementFactory::make("videoscale")
            .property("add-borders", true)
            .build()?;
        let caps = gst::Caps::builder("video/x-raw")
            .field("format", "BGRx")
            .field("width", WIDTH as i32)
            .field("height", HEIGHT as i32)
            .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
            .build();
        let sink = gst_app::AppSink::builder().caps(&caps).sync(false).build();
        let channel = Arc::clone(&self.channel);
        sink.set_callbacks(
            gst_app::AppSinkCallbacks::builder()
                .new_sample(move |sink| {
                    let sample = sink.pull_sample().map_err(|_| gst::FlowError::Eos)?;
                    send_frame(channel.get_ref(), &sample).map_err(|_| gst::FlowError::Error)?;
                    Ok(gst::FlowSuccess::Ok)
                })
                .build(),
        );
        let pipeline = gst::Pipeline::default();
        let elements = [source, &watchdog, &converter, &scaler, sink.upcast_ref()];
        pipeline.add_many(elements)?;
        gst::Element::link_many(elements)?;
        Ok(pipeline)
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.revoke();
    }
}

fn send_frame(socket: &Socket, sample: &gst::Sample) -> Result<()> {
    use gst_video::{VideoFormat, VideoFrameExt, VideoFrameRef, VideoInfo};

    let info = VideoInfo::from_caps(sample.caps().ok_or("missing frame caps")?)?;
    if info.format() != VideoFormat::Bgrx
        || info.width() != WIDTH as u32
        || info.height() != HEIGHT as u32
    {
        return Err("unexpected stage video format".into());
    }
    let buffer = sample.buffer().ok_or("missing frame buffer")?;
    let frame = VideoFrameRef::from_buffer_ref_readable(buffer, &info)?;
    let stride = usize::try_from(frame.plane_stride()[0])?;
    let data = frame.plane_data(0)?;
    if stride < ROW_BYTES || data.len() < stride * (HEIGHT - 1) + ROW_BYTES {
        return Err("invalid stage video stride".into());
    }

    let mut packet = [0; ROW_BYTES * HEIGHT];
    for (line, row) in packet.as_chunks_mut::<ROW_BYTES>().0.iter_mut().enumerate() {
        row.copy_from_slice(&data[line * stride..line * stride + ROW_BYTES]);
        for pixel in row.as_chunks_mut::<4>().0 {
            pixel[3] = 0;
        }
    }
    match socket.send(&packet) {
        Ok(count) if count == packet.len() => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
        Err(error) => Err(error.into()),
        Ok(_) => Err("short stage packet write".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::pending;

    #[tokio::test]
    async fn sends_a_packed_window_frame_and_closes_on_eos() {
        gst::init().unwrap();
        let (source_socket, receiver) = Socket::pair(Domain::UNIX, Type::SEQPACKET, None).unwrap();
        receiver.send(b"R").unwrap();
        let stage = Stage::connect(source_socket).await.unwrap();
        let source = gst::ElementFactory::make("videotestsrc")
            .property_from_str("pattern", "red")
            .property("num-buffers", 1)
            .build()
            .unwrap();
        let pipeline = stage.pipeline(&source).unwrap();
        crate::preview::play_until(
            &pipeline,
            async {
                tokio::time::timeout(Duration::from_secs(3), pending::<()>()).await?;
                Ok(())
            },
            || stage.revoke(),
        )
        .await
        .unwrap();

        receiver.set_nonblocking(true).unwrap();
        let mut receiver = &receiver;
        let mut packet = [0; ROW_BYTES * HEIGHT + 1];
        assert_eq!(receiver.read(&mut packet).unwrap(), ROW_BYTES * HEIGHT);
        let middle = (HEIGHT / 2) * ROW_BYTES + (WIDTH / 2) * 4;
        assert_eq!(&packet[middle..middle + 4], &[0, 0, 255, 0]);
        assert_eq!(receiver.read(&mut packet).unwrap(), 0);
    }

    #[tokio::test]
    async fn refuses_a_stream_socket() {
        let (socket, _peer) = Socket::pair(Domain::UNIX, Type::STREAM, None).unwrap();
        assert!(
            Stage::connect(socket)
                .await
                .err()
                .unwrap()
                .to_string()
                .contains("SEQPACKET")
        );
    }

    #[tokio::test]
    async fn waits_for_black_commit_after_halting_writes() {
        let (socket, receiver) = Socket::pair(Domain::UNIX, Type::SEQPACKET, None).unwrap();
        receiver.send(b"R").unwrap();
        let stage = Stage::connect(socket).await.unwrap();
        stage.request_blank();

        receiver.set_nonblocking(true).unwrap();
        assert_eq!((&receiver).read(&mut [0; 1]).unwrap(), 0);
        receiver.send(b"B").unwrap();
        stage.confirm_blank().await.unwrap();
    }

    #[tokio::test]
    async fn stalls_without_eos_still_request_blanking() {
        gst::init().unwrap();
        let (socket, receiver) = Socket::pair(Domain::UNIX, Type::SEQPACKET, None).unwrap();
        receiver.send(b"R").unwrap();
        let stage = Stage::connect(socket).await.unwrap();
        let source = gst_app::AppSrc::builder()
            .is_live(true)
            .caps(
                &gst::Caps::builder("video/x-raw")
                    .field("format", "BGRx")
                    .field("width", WIDTH as i32)
                    .field("height", HEIGHT as i32)
                    .field("framerate", gst::Fraction::new(30, 1))
                    .build(),
            )
            .build();
        let pipeline = stage.pipeline(source.upcast_ref()).unwrap();
        source
            .push_buffer(gst::Buffer::with_size(ROW_BYTES * HEIGHT).unwrap())
            .unwrap();
        let result = crate::preview::play_until(
            &pipeline,
            async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                Err("pipeline never reported the stall".into())
            },
            || stage.request_blank(),
        )
        .await;
        let error = result.unwrap_err();
        let error = error.downcast_ref::<gst::glib::Error>().unwrap();
        assert!(error.matches(gst::StreamError::Failed));
        assert_eq!(error.message(), "Watchdog triggered");

        receiver.set_nonblocking(true).unwrap();
        let mut packet = [0; ROW_BYTES * HEIGHT];
        assert_eq!((&receiver).read(&mut packet).unwrap(), packet.len());
        assert_eq!((&receiver).read(&mut packet).unwrap(), 0);
    }
}
