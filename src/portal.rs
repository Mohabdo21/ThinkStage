const WINDOW_SOURCE: u32 = 2;

/// Decoded ScreenCast stream metadata. A missing or invalid source type is `None`.
pub struct ScreenCastStream {
    pub node_id: u32,
    pub source_type: Option<u32>,
}

/// Return the PipeWire node ID only if the portal approved exactly one window.
pub fn window_node_id(streams: &[ScreenCastStream]) -> Option<u32> {
    let [stream] = streams else {
        return None;
    };

    // PipeWire reserves 0 for the core and u32::MAX for PW_ID_ANY.
    match (stream.source_type, stream.node_id) {
        (Some(WINDOW_SOURCE), 1..=0xffff_fffe) => Some(stream.node_id),
        _ => None,
    }
}
