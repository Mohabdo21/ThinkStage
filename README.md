# ThinkStage

ThinkStage is a Hyprland presentation tool in development for ThinkPads. The
goal is to show a selected window on an external display while keeping the
rest of your desktop private. The laptop preview and nested prototype are
available for testing. Physical HDMI behavior has not been verified.

## Run the laptop preview

Run from a terminal in your Hyprland session with every external display
disconnected. Keep them disconnected for the entire preview. ThinkStage checks
the monitor list before opening the picker and again before starting playback.
The preview is an ordinary Wayland window; it does not control what a projector
can show if you hotplug one.

On Arch, run from a Hyprland session with PipeWire and
`xdg-desktop-portal-hyprland` working. The ThinkStage build and both demos use
the `rust`, `pkgconf`, `gstreamer`, `gst-plugins-base-libs`,
`gst-plugins-bad-libs`, and `gst-plugin-pipewire` packages.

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

## Test external-display hotplug

[`examples/no-signal.lua`](examples/no-signal.lua) is a standalone Hyprland
0.57 test config for this ThinkPad's `eDP-1` panel. It disables every other
output, so a newly plugged-in projector should report **No Signal**. This test
checks the disabled starting state; it does not send a slate over HDMI.

1. Disconnect the projector, save your work, and log out of your normal Hyprland
   session. Log in on a text console, change to the ThinkStage checkout, and
   run:

   ```sh
   start-hyprland -- --config "$PWD/examples/no-signal.lua"
   ```

2. Plug in the projector, then unplug and reconnect it. The laptop panel should
   stay on and the projector should never show the desktop.
3. Disconnect the projector, then press **Super+Shift+Esc** to exit the test
   session. Start your normal session as usual.

## First-frame guard prototype

[`patches/hyprland-0.57.2-first-frame.patch`](patches/hyprland-0.57.2-first-frame.patch)
applies to a separate checkout of Hyprland `v0.57.2`. Set
`HYPRLAND_THINKSTAGE_OUTPUT` to one exact connector name in the patched
compositor's launch environment. Use the standalone `no-signal.lua` config
alongside it so other external outputs stay disabled.

The patch reserves that connector before it enters Hyprland's desktop layout.
It allocates and clears an XRGB8888 buffer, tests the output state, and submits
the buffer with the enable commit. Preparation or test failure leaves the
output unavailable to desktop rendering.
[Hyprland's monitor code](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/output/Monitor.cpp)
can commit a buffer before normal render hooks run; the prototype instead uses
the output transaction described in the [Linux DRM/KMS documentation](https://docs.kernel.org/gpu/drm-kms.html).

Use a nested session for this prototype. The reserved output stays black until
ThinkStage sends frames from a portal-approved window through an inherited
[Unix sequenced-packet socket](https://man7.org/linux/man-pages/man7/unix.7.html).
The compositor opens no public presentation socket. Disconnect, portal closure,
and pipeline stop revoke the share. If the capture backend stops supplying
frames without closing the session, ThinkStage revokes the share after two
seconds. On stop, ThinkStage waits for the compositor to confirm the black
commit. Run the launcher again to make another selection. Headless tests cannot
verify physical HDMI scanout, hotplug or resume.

### Build the patched compositor

Follow [Hyprland's build instructions](https://wiki.hypr.land/Getting-Started/Installation/)
for the system dependencies. On Arch with Hyprland already installed, check
that `base-devel`, `cmake`, `clang`, `hyprwayland-scanner`,
`hyprland-protocols`, and `xorgproto` are also installed. The prototype was
tested with Aquamarine `0.16.0`.

From the root of your ThinkStage checkout:

```sh
hyprland="$PWD/../Hyprland-ThinkStage"
git clone --recurse-submodules --branch v0.57.2 \
  https://github.com/hyprwm/Hyprland.git "$hyprland"
git -C "$hyprland" apply --check "$PWD/patches/hyprland-0.57.2-first-frame.patch"
git -C "$hyprland" apply "$PWD/patches/hyprland-0.57.2-first-frame.patch"
cmake -S "$hyprland" -B "$hyprland/build" \
  -DCMAKE_BUILD_TYPE=Release -DCMAKE_CXX_COMPILER=clang++
cmake --build "$hyprland/build" --target Hyprland --parallel 4
```

Use `"$hyprland/build/Hyprland"` for the nested demo. You don't need to
install this build or replace your system compositor. Upstream code in the
patch retains [Hyprland's license](patches/Hyprland-LICENSE).

The patch includes the `ThinkStage.*` tests for Hyprland's debug test build.
The real-buffer lifecycle test is opt-in. Run it inside a Wayland session
with a GPU render node available:

```sh
./build/hyprland_gtests --gtest_also_run_disabled_tests \
  --gtest_filter=ThinkStage.DISABLED_NestedHeadlessLifecycle
```

## Try the guarded portal path in a nested session

From the ThinkStage checkout in your normal Wayland session, build ThinkStage
and pass the path to the patched executable. The launcher requires Python 3,
`bubblewrap`, `hyprctl`, and a GPU render node. It starts a separate compositor
with only render nodes exposed, so it cannot drive a physical output.

```sh
cargo build --locked
python examples/nested-stage.py "$PWD/../Hyprland-ThinkStage/build/Hyprland"
```

Pick one app from the portal's **Windows** tab. The headless output does not
open a preview window. Close the source or press Ctrl+C to end the test.
The prototype uses fixed 160x90 BGRx packets from
[GStreamer AppSink](https://gstreamer.freedesktop.org/documentation/app/appsink.html).

For an idle-source check, choose a static window and leave it untouched for
two minutes. It should keep sharing until you close the window or press Ctrl+C.
A timeout while the window is still open means this test did not pass.

## First physical HDMI test: black only

Use a spare monitor on the ThinkPad's built-in `HDMI-A-1` connector. This test
runs the patched compositor without a capture stream. The laptop's `eDP-1`
panel shows a magenta background so a desktop frame on HDMI is easy to spot.

1. Unplug HDMI, save your work, and log out of your normal Wayland session.
   Log in on a text console as your regular user. From the ThinkStage checkout,
   set `patched` to the absolute path of your patched Hyprland binary and run:

   ```sh
   patched=/path/to/patched/Hyprland
   env -u WAYLAND_DISPLAY -u DISPLAY -u HYPRLAND_INSTANCE_SIGNATURE \
     -u HYPRLAND_THINKSTAGE_STDIN HYPRLAND_NO_SD_VARS=1 HYPRLAND_NO_SD_NOTIFY=1 \
     HYPRLAND_THINKSTAGE_OUTPUT=HDMI-A-1 \
     start-hyprland --path "$patched" -- --config "$PWD/examples/hdmi-black.lua"
   ```

2. Confirm the laptop panel is magenta. Plug in HDMI, then unplug and reconnect
   it. On both connections, the external display should acquire a signal and
   show black. No signal while the link comes up is fine; a display that never
   acquires a signal does not verify the black-frame commit.
3. With HDMI connected, press **Super+Shift+S** to suspend, then wake the laptop.
   The laptop should return to magenta and HDMI should return to black. If the
   external screen ever shows magenta or desktop content, record which transition
   caused it and stop the test.
4. Unplug HDMI before pressing **Super+Shift+Esc** to exit. Start your normal
   session again.

A monitor is enough for a smoke test. To check for a single stray frame, record
the HDMI signal before each transition with a capture device that can record at
the output's refresh rate. Verify that the recording reacquires the link;
missing frames during reacquisition are inconclusive.

## Verify

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
