--!nonstrict
-- Bar widget: visible only while ergosteam has a controller.
-- Xbox logo = Xbox mode (virtual Xbox 360 pad), mouse = desktop mode. Left click switches.
-- Talks to the running service via `ergosteam mode` ("<connected|none>\t<xbox|desktop>").

local CMD = "ergosteam mode"
local GLYPHS = { xbox = "brand-xbox", desktop = "mouse" }
local TIPS = {
  xbox = "Steam Controller: Xbox 360 pad (browsers, Wine, games) — click for desktop mode",
  desktop = "Steam Controller: desktop mouse — click for Xbox mode",
}

local function apply(r)
  if not r then return end
  local conn, mode = (r.stdout or ""):match("^(%a+)\t(%a+)")
  if not conn then
    barWidget.setVisible(false)
    return
  end
  barWidget.setVisible(conn == "connected")
  barWidget.setGlyph(GLYPHS[mode] or "device-gamepad-2")
  barWidget.setTooltip(TIPS[mode] or "Steam Controller")
end

function update()
  noctalia.setUpdateInterval(2000)
  noctalia.runAsync(CMD, apply)
end

function onClick()
  noctalia.runAsync(CMD .. " toggle", function(r)
    if r and r.exitCode ~= 0 then
      noctalia.notifyError("ergosteam", noctalia.string.trim(r.stderr or "Switch failed"))
    end
    apply(r)
  end)
end
