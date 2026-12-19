//! Ready-made scripts for the Scripts page library. Each one is plain G Hub style Lua.

pub struct Preset {
    pub name: &'static str,
    pub about: &'static str,
    pub code: &'static str,
}

pub const PRESETS: &[Preset] = &[
    Preset {
        name: "Rapid click on forward button",
        about: "Hold mouse forward (5) to click left very fast.",
        code: r#"-- Hold the forward side button to spam left click.
local GAP = 25 -- ms between clicks

function OnEvent(event, arg)
    if event == "MOUSE_BUTTON_PRESSED" and arg == 5 then
        repeat
            PressMouseButton(1)
            Sleep(10)
            ReleaseMouseButton(1)
            Sleep(GAP)
        until not IsMouseButtonPressed(5)
    end
end
"#,
    },
    Preset {
        name: "Auto-run toggle",
        about: "Mouse back (4) holds W until you press it again.",
        code: r#"-- Tap the back side button to start running, tap again to stop.
local running = false

function OnEvent(event, arg)
    if event == "MOUSE_BUTTON_PRESSED" and arg == 4 then
        running = not running
        if running then PressKey("w") else ReleaseKey("w") end
    end
end
"#,
    },
    Preset {
        name: "Spam interact while holding",
        about: "Hold forward (5) to tap E over and over.",
        code: r#"-- Hold the forward side button to tap E repeatedly (pick up, open, loot).
function OnEvent(event, arg)
    if event == "MOUSE_BUTTON_PRESSED" and arg == 5 then
        repeat
            PressAndReleaseKey("e")
            Sleep(40)
        until not IsMouseButtonPressed(5)
    end
end
"#,
    },
    Preset {
        name: "Copy and paste on side buttons",
        about: "Back (4) copies, forward (5) pastes.",
        code: r#"function OnEvent(event, arg)
    if event == "MOUSE_BUTTON_PRESSED" and arg == 4 then
        PressKey("lctrl"); PressAndReleaseKey("c"); ReleaseKey("lctrl")
    elseif event == "MOUSE_BUTTON_PRESSED" and arg == 5 then
        PressKey("lctrl"); PressAndReleaseKey("v"); ReleaseKey("lctrl")
    end
end
"#,
    },
    Preset {
        name: "Crouch jump",
        about: "Forward (5) jumps then crouches mid-air.",
        code: r#"-- Space, a short wait, then hold Ctrl while the button is held.
function OnEvent(event, arg)
    if event == "MOUSE_BUTTON_PRESSED" and arg == 5 then
        PressAndReleaseKey("spacebar")
        Sleep(60)
        PressKey("lctrl")
    elseif event == "MOUSE_BUTTON_RELEASED" and arg == 5 then
        ReleaseKey("lctrl")
    end
end
"#,
    },
    Preset {
        name: "Controller: hold RB to spam Space",
        about: "While RB is held, Space is tapped quickly.",
        code: r#"-- Holding RB on the controller taps Space quickly.
function OnEvent(event, arg)
    if event == "CONTROLLER_BUTTON_PRESSED" and arg == "RB" then
        repeat
            PressAndReleaseKey("spacebar")
            Sleep(50)
        until not IsControllerButtonPressed("RB")
    end
end
"#,
    },
    Preset {
        name: "Controller: Back to screenshot",
        about: "Back/Share takes a Windows screenshot (Win+Shift+S).",
        code: r#"function OnEvent(event, arg)
    if event == "CONTROLLER_BUTTON_PRESSED" and arg == "Back" then
        PressKey("lgui"); PressKey("lshift"); PressAndReleaseKey("s")
        ReleaseKey("lshift"); ReleaseKey("lgui")
    end
end
"#,
    },
    Preset {
        name: "Show every event",
        about: "Logs every button event so you can see the names to use.",
        code: r#"EnablePrimaryMouseButtonEvents(true)

function OnEvent(event, arg)
    OutputLogMessage("%s  %s\n", event, tostring(arg))
end
"#,
    },
    Preset {
        name: "Fine mouse pull (precision)",
        about: "Hold left click to pull the mouse down by 1.35 pixels a step, using whole numbers.",
        code: r#"-- Mouse precision 100: every number below is in hundredths of a pixel.
-- (You can set this on the script instead: Mouse precision > 100.)
SetMousePrecision(100)

local DOWN = 135   -- 1.35 pixels down each step
local SIDE = -20   -- 0.20 pixels left each step
local STEP = 5     -- ms between steps

function OnEvent(event, arg)
    if event == "MOUSE_BUTTON_PRESSED" and arg == 1 then
        repeat
            -- Whole pixels move now; the fractions are kept and added to the next step.
            MoveMouseRelative(SIDE, DOWN)
            Sleep(STEP)
        until not IsMouseButtonPressed(1)
    end
end
"#,
    },
];

#[cfg(test)]
mod tests {
    #[test]
    fn presets_compile() {
        let lua = mlua::Lua::new();
        for p in super::PRESETS {
            lua.load(p.code).set_name(p.name).into_function().unwrap_or_else(|e| panic!("{}: {e}", p.name));
        }
    }
}
