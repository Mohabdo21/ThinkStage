mod preview;

use std::{error::Error, os::fd::OwnedFd, process::ExitCode};

use ashpd::desktop::{
    PersistMode, ResponseError, Session,
    screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType},
};
use futures_util::StreamExt;
use thinkstage::portal::{ScreenCastStream, window_node_id};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if matches!(
                error.downcast_ref::<ashpd::Error>(),
                Some(ashpd::Error::Response(ResponseError::Cancelled))
            ) {
                return ExitCode::SUCCESS;
            }
            eprintln!("thinkstage: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<()> {
    preview::require_laptop_display()?;
    gst::init()?;
    for element in ["pipewiresrc", "videoconvert", "waylandsink"] {
        if gst::ElementFactory::find(element).is_none() {
            return Err(format!("missing GStreamer element {element}; see README.md").into());
        }
    }

    let portal = Screencast::new().await?;
    if !portal
        .available_source_types()
        .await?
        .contains(SourceType::WINDOW)
    {
        return Err("the ScreenCast portal does not advertise window capture".into());
    }
    let session = portal.create_session(Default::default()).await?;
    let result = run_session(&portal, &session).await;
    // The portal may already have closed the session.
    let _ = session.close().await;
    result
}

async fn run_session(portal: &Screencast, session: &Session<Screencast>) -> Result<()> {
    let closed = session.receive_closed().await?;
    let stop = async {
        tokio::pin!(closed);
        tokio::select! {
            _ = closed.next() => Ok(()),
            signal = tokio::signal::ctrl_c() => Ok(signal?),
        }
    };
    tokio::pin!(stop);

    let (remote, node_id, serial) = tokio::select! {
        biased;
        result = &mut stop => return result,
        selected = select_window(portal, session) => selected?,
    };
    preview::require_laptop_display()?;
    let pipeline = preview::pipeline(&remote, node_id, serial)?;
    eprintln!("ThinkStage preview. Press Ctrl+C to stop.");
    preview::play(&pipeline, stop).await
}

async fn select_window(
    portal: &Screencast,
    session: &Session<Screencast>,
) -> Result<(OwnedFd, u32, Option<u64>)> {
    let options = SelectSourcesOptions::default()
        .set_sources(SourceType::WINDOW)
        .set_cursor_mode(CursorMode::HIDDEN)
        .set_multiple(false)
        .set_persist_mode(PersistMode::DoNot);
    portal.select_sources(session, options).await?.response()?;
    let response = portal
        .start(session, None, Default::default())
        .await?
        .response()?;
    let [stream] = response.streams() else {
        return Err("select exactly one window in the portal picker".into());
    };
    let selected = ScreenCastStream {
        node_id: stream.pipe_wire_node_id(),
        source_type: stream.source_type().map(|source| source.bits()),
    };
    let node_id = window_node_id(std::slice::from_ref(&selected)).ok_or_else(|| {
        format!(
            "portal stream rejected: source_type={:?} (expected 2 for a window), PipeWire node ID={}. Select an app from the picker's Windows tab.",
            selected.source_type, selected.node_id
        )
    })?;
    let remote = portal
        .open_pipe_wire_remote(session, Default::default())
        .await?;
    Ok((remote, node_id, stream.pipewire_serial()))
}
