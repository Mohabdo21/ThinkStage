# ThinkStage

ThinkStage is a Hyprland presentation tool in development for ThinkPads. The
goal is to show a selected window on an external display while keeping the
rest of your desktop private.

## Run the laptop preview

Run from a terminal in your Hyprland session with every external display
disconnected. Keep them disconnected for the entire preview. ThinkStage checks
the monitor list before opening the picker and again before starting playback.
The preview is an ordinary Wayland window; it does not control what a projector
can show if you hotplug one.

On Arch, the build uses Cargo, `pkgconf`, and `gstreamer`. The preview uses
`xdg-desktop-portal-hyprland`, PipeWire, and the GStreamer elements from
`gst-plugin-pipewire`, `gst-plugins-base-libs`, and `gst-plugins-bad-libs`.

```sh
cargo run --locked
```

In the system picker, open the **Windows** tab and choose one app window.
ThinkStage checks the returned
[ScreenCast stream metadata](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html)
before opening the portal's PipeWire connection. If the picker offers a whole
monitor or workspace, that selection is rejected. ThinkStage requests no
persistent permission and stops when the portal closes the session or you
press Ctrl+C.

## Verify

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
