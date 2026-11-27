use std::{
    future::Future,
    os::fd::{AsRawFd, OwnedFd},
    process::Command,
};

use futures_util::StreamExt;
use gst::prelude::*;
use serde_json::Value;

use crate::Result;

pub fn require_laptop_display() -> Result<()> {
    let output = Command::new("hyprctl")
        .args(["-j", "monitors", "all"])
        .output()?;
    if !output.status.success() {
        return Err("could not query Hyprland outputs".into());
    }
    verify_laptop_display(&output.stdout)
}

fn verify_laptop_display(json: &[u8]) -> Result<()> {
    let monitors: Vec<Value> = serde_json::from_slice(json)?;
    if let [monitor] = monitors.as_slice()
        && monitor["name"]
            .as_str()
            .is_some_and(|name| name.starts_with("eDP-"))
        && monitor["disabled"].as_bool() == Some(false)
    {
        return Ok(());
    }
    Err("preview requires only the enabled internal panel; disconnect external displays".into())
}

pub fn pipeline(remote: &OwnedFd, node_id: u32, serial: Option<u64>) -> Result<gst::Pipeline> {
    let source = source(remote, node_id, serial)?;
    let converter = gst::ElementFactory::make("videoconvert").build()?;
    let sink = gst::ElementFactory::make("waylandsink").build()?;
    let pipeline = gst::Pipeline::default();
    pipeline.add_many([&source, &converter, &sink])?;
    gst::Element::link_many([&source, &converter, &sink])?;
    Ok(pipeline)
}

pub fn source(remote: &OwnedFd, node_id: u32, serial: Option<u64>) -> Result<gst::Element> {
    let properties = gst::Structure::builder("properties")
        .field("node.dont-fallback", "true")
        .field("node.dont-reconnect", "true")
        .field("node.dont-move", "true")
        .build();
    let source = gst::ElementFactory::make("pipewiresrc")
        .property("fd", remote.as_raw_fd())
        .property("keepalive-time", 0i32)
        .property("resend-last", false)
        .property("stream-properties", properties);
    Ok(match serial {
        Some(serial) => source.property("target-object", serial.to_string()),
        // Older portals return only an object ID. PipeWire's path property parses it as an int.
        None => source.property("path", i32::try_from(node_id)?.to_string()),
    }
    .build()?)
}

pub async fn play(pipeline: &gst::Pipeline, stop: impl Future<Output = Result<()>>) -> Result<()> {
    play_until(pipeline, stop, || {}).await
}

pub async fn play_until(
    pipeline: &gst::Pipeline,
    stop: impl Future<Output = Result<()>>,
    on_stop: impl FnOnce(),
) -> Result<()> {
    let bus = pipeline
        .bus()
        .ok_or("preview pipeline has no message bus")?;
    let mut messages = bus.stream();
    tokio::pin!(stop);
    let outcome = tokio::select! {
        biased;
        result = &mut stop => result,
        result = async {
            pipeline.set_state(gst::State::Playing)?;
            while let Some(message) = messages.next().await {
                match message.view() {
                    gst::MessageView::Eos(_) => return Ok(()),
                    gst::MessageView::Error(error) => return Err(error.error().into()),
                    _ => (),
                }
            }
            Err("preview message bus closed".into())
        } => result,
    };
    on_stop();
    let cleanup = pipeline.set_state(gst::State::Null);
    outcome?;
    cleanup?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{play, verify_laptop_display};
    use gst::prelude::*;
    use std::{future::ready, time::Duration};

    #[test]
    fn requires_one_enabled_internal_display() {
        assert!(verify_laptop_display(br#"[{"name":"eDP-1","disabled":false}]"#).is_ok());
        for monitors in [
            &b"[]"[..],
            br#"[{"name":"HDMI-A-1","disabled":false}]"#,
            br#"[{"name":"eDP-1","disabled":true}]"#,
            br#"[{"name":"eDP-1","disabled":false},{"name":"DP-1","disabled":true}]"#,
            br#"[{"name":"eDP-1"}]"#,
            b"invalid JSON",
        ] {
            assert!(verify_laptop_display(monitors).is_err(), "{monitors:?}");
        }
    }

    #[tokio::test]
    async fn stops_pipeline_on_end_of_stream() {
        gst::init().unwrap();
        let pipeline = gst::parse::launch("fakesrc num-buffers=1 ! fakesink")
            .unwrap()
            .downcast::<gst::Pipeline>()
            .unwrap();
        play(&pipeline, async {
            tokio::time::sleep(Duration::from_secs(3)).await;
            Err("pipeline did not reach end of stream".into())
        })
        .await
        .unwrap();
        assert_eq!(pipeline.current_state(), gst::State::Null);
    }

    #[tokio::test]
    async fn stops_pipeline_when_cancelled() {
        gst::init().unwrap();
        let pipeline = gst::parse::launch("fakesrc is-live=true ! fakesink")
            .unwrap()
            .downcast::<gst::Pipeline>()
            .unwrap();
        pipeline.set_state(gst::State::Playing).unwrap();
        play(&pipeline, ready(Ok(()))).await.unwrap();
        assert_eq!(pipeline.current_state(), gst::State::Null);
    }
}
