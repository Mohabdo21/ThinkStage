"""Run one portal share against a headless output in a nested compositor."""

import argparse
import os
import signal
import socket
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = "HDMI-A-ThinkStageTest"


def create_outputs(compositor, runtime, environment):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        ipc = next(runtime.glob("hypr/*/.socket.sock"), None)
        if ipc:
            environment["HYPRLAND_INSTANCE_SIGNATURE"] = ipc.parent.name
            for name in ("eDP-1", OUTPUT):
                reply = subprocess.check_output(
                    ["hyprctl", "output", "create", "headless", name],
                    env=environment,
                    text=True,
                    timeout=5,
                )
                if reply.strip() != "ok":
                    raise RuntimeError(reply.strip())
            return
        if compositor.poll() is not None:
            break
        time.sleep(0.05)
    raise RuntimeError("nested Hyprland did not open its IPC socket")


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def run(hyprland, thinkstage, runtime):
    parent = Path(os.environ["XDG_RUNTIME_DIR"]) / os.environ["WAYLAND_DISPLAY"]
    config = ROOT / "examples/no-signal.lua"
    environment = os.environ.copy()
    environment.pop("HYPRLAND_INSTANCE_SIGNATURE", None)
    environment.update(
        XDG_RUNTIME_DIR=str(runtime),
        WAYLAND_DISPLAY=str(parent),
        DBUS_SESSION_BUS_ADDRESS=f"unix:path={runtime}/no-bus",
        HYPRLAND_NO_SD_VARS="1",
        HYPRLAND_THINKSTAGE_OUTPUT=OUTPUT,
        HYPRLAND_THINKSTAGE_STDIN="1",
    )
    command = [
        "bwrap",
        "--die-with-parent",
        "--ro-bind",
        "/",
        "/",
        "--dev",
        "/dev",
        "--bind",
        str(runtime),
        str(runtime),
    ]
    for node in Path("/dev/dri").glob("renderD*"):
        command.extend(["--dev-bind", str(node), str(node)])
    command.extend([str(hyprland), "--config", str(config)])

    compositor_socket, source_socket = socket.socketpair(type=socket.SOCK_SEQPACKET)
    log = runtime / "compositor.log"
    with compositor_socket, source_socket, log.open("wb") as output:
        compositor = subprocess.Popen(
            command,
            env=environment,
            stdin=compositor_socket,
            stdout=output,
            stderr=output,
            start_new_session=True,
        )
        compositor_socket.close()
        try:
            create_outputs(compositor, runtime, environment)
            producer = subprocess.Popen(
                [str(thinkstage), "--stage"], stdin=source_socket
            )
            source_socket.close()
            try:
                return producer.wait()
            except KeyboardInterrupt:
                producer.send_signal(signal.SIGINT)
                return producer.wait(timeout=5)
            finally:
                stop(producer)
        except (RuntimeError, subprocess.SubprocessError):
            print(log.read_text(errors="replace")[-4000:])
            raise
        finally:
            stop(compositor)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("hyprland", type=Path, help="absolute path to patched Hyprland")
    parser.add_argument(
        "--thinkstage",
        type=Path,
        default=ROOT / "target/debug/thinkstage",
        help="path to the built ThinkStage executable",
    )
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="ts.", dir="/tmp") as directory:
        raise SystemExit(
            run(args.hyprland.resolve(), args.thinkstage.resolve(), Path(directory))
        )
