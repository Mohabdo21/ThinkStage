-- Standalone physical test: keep the laptop panel on and disable other outputs.
hl.monitor({ output = "eDP-1", mode = "preferred", position = "auto", scale = 1 })
hl.monitor({ output = "", disabled = true })

hl.config({
    animations = { enabled = false },
    misc = {
        background_color = "rgb(ff00ff)",
        disable_hyprland_logo = true,
        disable_splash_rendering = true,
    },
    ecosystem = { no_donation_nag = true, no_update_news = true },
    debug = {
        disable_logs = false,
        enable_stdout_logs = true,
    },
})

hl.bind("SUPER + SHIFT + Escape", hl.dsp.exit())
hl.bind("SUPER + SHIFT + S", hl.dsp.exec_cmd("systemctl suspend"))
