-- Standalone Hyprland 0.57 test config for the ThinkPad's internal panel.
hl.monitor({ output = "eDP-1", mode = "preferred", position = "auto", scale = 1 })
hl.monitor({ output = "", disabled = true })

hl.bind("SUPER + SHIFT + Escape", hl.dsp.exit())
