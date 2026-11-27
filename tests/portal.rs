use thinkstage::portal::{ScreenCastStream, window_node_id};

const WINDOW: ScreenCastStream = ScreenCastStream {
    node_id: 42,
    source_type: Some(2),
};

#[test]
fn accepts_one_window() {
    assert_eq!(window_node_id(&[WINDOW]), Some(42));
}

#[test]
fn rejects_zero_or_multiple_streams() {
    assert_eq!(window_node_id(&[]), None);
    assert_eq!(window_node_id(&[WINDOW, WINDOW]), None);
}

#[test]
fn rejects_non_window_or_untyped_stream() {
    for source_type in [None, Some(0), Some(1), Some(3), Some(4), Some(8)] {
        let stream = ScreenCastStream {
            source_type,
            ..WINDOW
        };
        assert_eq!(window_node_id(&[stream]), None, "{source_type:?}");
    }
}

#[test]
fn rejects_reserved_pipewire_node_ids() {
    for node_id in [0, u32::MAX] {
        let stream = ScreenCastStream { node_id, ..WINDOW };
        assert_eq!(window_node_id(&[stream]), None, "{node_id}");
    }
}
