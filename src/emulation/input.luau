-- Padloom emulation, part 5: input. The real keyboard, mouse and controller drive
-- UserInputService, ContextActionService, the player's Mouse and the emulated GUI.
-- VirtualInputManager, VirtualUser and the mouse1click() family are Padloom extensions that
-- send real input back out.
local E = ...
local pl, typeOf, fire, G, Enum, class, classes, data, D, emit = E.pl, E.typeof, E.fire, E.globals, E.Enum, E.class, E.classes, E.data, E.D, E.emit
local Vector3, Vector2, Color3, UDim2, UDim = E.Vector3, E.Vector2, E.Color3, E.UDim2, E.UDim
local KeyCode, UIT, State = Enum.KeyCode, Enum.UserInputType, Enum.UserInputState

-- KeyCode <-> Windows virtual key.
local vkOf, keyOfVk = {}, {}
do
    local map = {
        Backspace = 0x08, Tab = 0x09, Return = 0x0D, Pause = 0x13, Escape = 0x1B, Space = 0x20, Quote = 0xDE, Comma = 0xBC, Minus = 0xBD, Period = 0xBE, Slash = 0xBF,
        Semicolon = 0xBA, Equals = 0xBB, LeftBracket = 0xDB, BackSlash = 0xDC, RightBracket = 0xDD, Backquote = 0xC0, Delete = 0x2E,
        KeypadPeriod = 0x6E, KeypadDivide = 0x6F, KeypadMultiply = 0x6A, KeypadMinus = 0x6D, KeypadPlus = 0x6B,
        Up = 0x26, Down = 0x28, Right = 0x27, Left = 0x25, Insert = 0x2D, Home = 0x24, End = 0x23, PageUp = 0x21, PageDown = 0x22,
        NumLock = 0x90, CapsLock = 0x14, ScrollLock = 0x91, RightShift = 0xA1, LeftShift = 0xA0, RightControl = 0xA3, LeftControl = 0xA2,
        RightAlt = 0xA5, LeftAlt = 0xA4, LeftSuper = 0x5B, RightSuper = 0x5C, Print = 0x2C,
    }
    for i = 0, 25 do map[string.char(65 + i)] = 65 + i end
    for i, name in { "Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine" } do
        map[name] = 0x2F + i
        map["Keypad" .. name] = 0x5F + i
    end
    for i = 1, 15 do map["F" .. i] = 0x6F + i end
    for name, vk in map do
        vkOf[KeyCode[name]] = vk
        keyOfVk[vk] = KeyCode[name]
    end
end
E.vkOf = vkOf

-- Controller buttons by the name Padloom gives them, as a bit in the button mask.
local padBit = {}
do
    local names = { X = "ButtonX", Y = "ButtonY", A = "ButtonA", B = "ButtonB", RB = "ButtonR1", LB = "ButtonL1", RS = "ButtonR3", LS = "ButtonL3", Start = "ButtonStart", Back = "ButtonSelect", DPadLeft = "DPadLeft", DPadRight = "DPadRight", DPadUp = "DPadUp", DPadDown = "DPadDown" }
    for i, name in pl.pad_names do
        if names[name] then padBit[KeyCode[names[name]]] = i - 1 end
    end
    padBit[KeyCode.ButtonL2], padBit[KeyCode.ButtonR2] = 30, 31
end
local mouseType = { [0x01] = UIT.MouseButton1, [0x02] = UIT.MouseButton2, [0x04] = UIT.MouseButton3 }
local mouseVk = { [UIT.MouseButton1] = 0x01, [UIT.MouseButton2] = 0x02, [UIT.MouseButton3] = 0x04 }

local input = { viewX = 0, viewY = 0, viewW = 800, viewH = 600, mouseX = 0, mouseY = 0, window = 0, pad = 0, lt = 0, rt = 0, lx = 0, ly = 0, rx = 0, ry = 0, padConnected = false, moved = Vector2.zero, frameDelta = Vector2.zero, last = UIT.Keyboard, focused = nil }
E.input = input
E.inputHooks = {} -- f(inputObject, began, processed)

local InputObject = E.typed("InputObject")
function InputObject:IsModifierKeyDown(modifier)
    modifier = E.toEnum(Enum.ModifierKey, modifier)
    if not modifier then error("IsModifierKeyDown: Enum.ModifierKey expected", 2) end
    local n = modifier.Name
    if n == "Shift" then return pl.down(0xA0) or pl.down(0xA1) end
    if n == "Ctrl" then return pl.down(0xA2) or pl.down(0xA3) end
    if n == "Alt" then return pl.down(0xA4) or pl.down(0xA5) end
    return pl.down(0x5B) or pl.down(0x5C)
end
function InputObject:__tostring() return "InputObject" end
local function inputObject(kind, code, state, position, delta)
    return setmetatable({ UserInputType = kind, KeyCode = code or KeyCode.Unknown, UserInputState = state, Position = position or Vector3.zero, Delta = delta or Vector3.zero }, InputObject)
end

---------------------------------------------------------------- GUI
local function textProps(spec)
    for k, v in { Text = "", TextColor3 = Color3.fromRGB(27, 42, 53), TextSize = 14, Font = Enum.Font.SourceSans, TextScaled = false, TextWrapped = false, TextXAlignment = Enum.TextXAlignment.Center, TextYAlignment = Enum.TextYAlignment.Center, TextTransparency = 0, RichText = false } do
        spec.props[k] = v
    end
    spec.optional = spec.optional or {}
    spec.optional.FontFace = "Font"
    spec.getters = spec.getters or {}
    spec.getters.TextBounds = function(inst, d) return E.textSize(d.props.Text, d.props.TextSize, if d.props.TextWrapped then inst.AbsoluteSize.X else nil) end
    return spec
end
class("GuiBase2d", "Instance", { abstract = true })
class("LayerCollector", "GuiBase2d", { abstract = true, props = { Enabled = true, ResetOnSpawn = true, ZIndexBehavior = Enum.ZIndexBehavior.Sibling } })
class("ScreenGui", "LayerCollector", { props = { DisplayOrder = 0, IgnoreGuiInset = false } })
local GuiObject = class("GuiObject", "GuiBase2d", {
    abstract = true,
    props = { Position = UDim2.new(), Size = UDim2.new(), AnchorPoint = Vector2.zero, Visible = true, ZIndex = 1, LayoutOrder = 0, Rotation = 0, BackgroundColor3 = Color3.fromRGB(163, 162, 165), BackgroundTransparency = 0, BorderSizePixel = 1, BorderColor3 = Color3.fromRGB(27, 42, 53), Active = false, ClipsDescendants = false, Selectable = false },
    events = { "MouseEnter", "MouseLeave", "MouseMoved", "InputBegan", "InputEnded", "InputChanged" },
})
class("Frame", "GuiObject")
class("ScrollingFrame", "GuiObject", { props = { CanvasSize = UDim2.new(0, 0, 2, 0), CanvasPosition = Vector2.zero, ScrollBarThickness = 12, ScrollingEnabled = true } })
class("TextLabel", "GuiObject", textProps({ props = {} }))
class("ImageLabel", "GuiObject", { props = { Image = "", ImageColor3 = Color3.new(1, 1, 1), ImageTransparency = 0, ScaleType = Enum.ScaleType.Stretch } })
class("GuiButton", "GuiObject", { abstract = true, props = { Active = true, AutoButtonColor = true, Modal = false, Selected = false }, events = { "Activated", "MouseButton1Click", "MouseButton2Click", "MouseButton1Down", "MouseButton1Up", "MouseButton2Down", "MouseButton2Up" } })
class("TextButton", "GuiButton", textProps({ props = {} }))
class("ImageButton", "GuiButton", { props = { Image = "", ImageColor3 = Color3.new(1, 1, 1), ImageTransparency = 0, ScaleType = Enum.ScaleType.Stretch } })
local TextBox = class("TextBox", "GuiObject", textProps({ props = { Active = true, PlaceholderText = "", ClearTextOnFocus = true, MultiLine = false, TextEditable = true }, events = { "Focused", "FocusLost" } }))
class("UICorner", "Instance", { props = { CornerRadius = UDim.new(0, 8) } })
class("UIStroke", "Instance", { props = { Color = Color3.new(), Thickness = 1, Transparency = 0, Enabled = true } })

-- Where an object is on screen: x, y, width, height in viewport pixels.
local function rect(inst)
    local d = data[inst]
    if d.flat.isa.LayerCollector then
        local inset = if d.flat.name == "ScreenGui" and not d.props.IgnoreGuiInset then E.guiInset else 0
        return 0, inset, input.viewW, input.viewH - inset
    end
    local parent = d.parent
    if not parent or not data[parent].flat.isa.GuiBase2d then return 0, 0, 0, 0 end
    local px, py, pw, ph = rect(parent)
    local pd = data[parent]
    if pd.flat.name == "ScrollingFrame" then
        px -= pd.props.CanvasPosition.X
        py -= pd.props.CanvasPosition.Y
    end
    local size, pos, anchor = d.props.Size, d.props.Position, d.props.AnchorPoint
    local w, h = pw * size.X.Scale + size.X.Offset, ph * size.Y.Scale + size.Y.Offset
    return px + pw * pos.X.Scale + pos.X.Offset - anchor.X * w, py + ph * pos.Y.Scale + pos.Y.Offset - anchor.Y * h, w, h
end
E.guiRect = rect
classes.GuiBase2d.getters.AbsolutePosition = function(inst)
    local x, y = rect(inst)
    return Vector2.new(x, y - (if data[inst].flat.isa.LayerCollector then 0 else E.guiInset))
end
classes.GuiBase2d.getters.AbsoluteSize = function(inst)
    local _, _, w, h = rect(inst)
    return Vector2.new(w, h)
end
classes.GuiBase2d.getters.AbsoluteRotation = function(inst, d) return if d.flat.isa.GuiObject then d.props.Rotation else 0 end

-- Every visible GuiObject the player has, back to front.
function E.guiObjects()
    local out = {}
    local gui = E.player and E.player:FindFirstChildOfClass("PlayerGui")
    if not gui then return out end
    local screens = {}
    for _, c in data[gui].children do
        local cd = data[c]
        if cd.flat.name == "ScreenGui" and cd.props.Enabled then screens[#screens + 1] = c end
    end
    table.sort(screens, function(a, b)
        if data[a].props.DisplayOrder == data[b].props.DisplayOrder then return data[a].id < data[b].id end
        return data[a].props.DisplayOrder < data[b].props.DisplayOrder
    end)
    local function walk(inst)
        local kids = {}
        for _, c in data[inst].children do
            if data[c].flat.isa.GuiObject and data[c].props.Visible then kids[#kids + 1] = c end
        end
        table.sort(kids, function(a, b)
            if data[a].props.ZIndex == data[b].props.ZIndex then return data[a].id < data[b].id end
            return data[a].props.ZIndex < data[b].props.ZIndex
        end)
        for _, c in kids do
            local x, y, w, h = rect(c)
            out[#out + 1] = { inst = c, x = x, y = y, w = w, h = h }
            walk(c)
        end
    end
    for _, s in screens do walk(s) end
    return out
end
local function under(x, y)
    local hits = {}
    for _, o in E.guiObjects() do
        if x >= o.x and x < o.x + o.w and y >= o.y and y < o.y + o.h then hits[#hits + 1] = o.inst end
    end
    return hits
end
-- The front-most object under the point that takes input (buttons, text boxes, Active objects).
local function sinking(hits)
    for i = #hits, 1, -1 do
        if data[hits[i]].props.Active then return hits[i] end
    end
    return nil
end

local hovered, pressed = {}, {}
local function releaseFocus(enter, obj)
    local box = input.focused
    if not box then return end
    input.focused = nil
    emit(box, "FocusLost", enter, obj)
    emit(E.services.UserInputService, "TextBoxFocusReleased", box)
end
local function focus(box)
    if input.focused == box then return end
    releaseFocus(false)
    input.focused = box
    if data[box].props.ClearTextOnFocus then box.Text = "" end
    emit(box, "Focused")
    emit(E.services.UserInputService, "TextBoxFocused", box)
end
TextBox.methods.CaptureFocus = function(self) D(self, "CaptureFocus") focus(self) end
TextBox.methods.ReleaseFocus = function(self, submitted)
    D(self, "ReleaseFocus")
    if input.focused == self then releaseFocus(submitted == true) end
end
TextBox.methods.IsFocused = function(self) D(self, "IsFocused") return input.focused == self end
table.insert(E.destroyHooks, function(inst)
    if input.focused == inst then input.focused = nil end
    hovered[inst] = nil
end)

-- Typing into the focused TextBox: letters, digits and the common punctuation of a US layout.
local typed = { Space = " ", Period = ".", Comma = ",", Minus = "-", Slash = "/", Semicolon = ";", Quote = "'", Equals = "=", Zero = "0", One = "1", Two = "2", Three = "3", Four = "4", Five = "5", Six = "6", Seven = "7", Eight = "8", Nine = "9" }
local shifted = { ["1"] = "!", ["2"] = "@", ["3"] = "#", ["4"] = "$", ["5"] = "%", ["6"] = "^", ["7"] = "&", ["8"] = "*", ["9"] = "(", ["0"] = ")", ["-"] = "_", ["="] = "+", [";"] = ":", ["'"] = "\"", [","] = "<", ["."] = ">", ["/"] = "?" }
local function typeKey(box, obj)
    local d = data[box]
    if not d.props.TextEditable then return end
    local name = obj.KeyCode.Name
    local shift = pl.down(0xA0) or pl.down(0xA1)
    if name == "Backspace" then
        local text = d.props.Text
        local cut = utf8.offset(text, -1)
        if cut then box.Text = string.sub(text, 1, cut - 1) end
    elseif name == "Return" then
        if d.props.MultiLine then box.Text = d.props.Text .. "\n" else releaseFocus(true, obj) end
    elseif name == "Escape" then
        releaseFocus(false, obj)
    elseif #name == 1 then
        box.Text = d.props.Text .. (if shift then name else string.lower(name))
    elseif typed[name] then
        local c = typed[name]
        box.Text = d.props.Text .. (if shift and shifted[c] then shifted[c] else c)
    end
end

---------------------------------------------------------------- ContextActionService
local CAS = E.class("ContextActionService", "Instance", { service = true })
local actions = {} -- newest last
local function bind(name, fn, priority, inputs)
    if type(name) ~= "string" then error("BindAction: string expected for the action name", 3) end
    if type(fn) ~= "function" then error("BindAction: function expected", 3) end
    local set = {}
    for _, v in inputs do
        if typeOf(v) ~= "EnumItem" or (v.EnumType ~= KeyCode and v.EnumType ~= UIT) then error("BindAction: inputs must be Enum.KeyCode or Enum.UserInputType", 3) end
        set[v] = true
    end
    for i = #actions, 1, -1 do
        if actions[i].name == name then table.remove(actions, i) end
    end
    table.insert(actions, { name = name, fn = fn, priority = priority, inputs = set, list = inputs, ctx = E.current })
    table.sort(actions, function(a, b) return a.priority < b.priority end)
end
CAS.methods.BindAction = function(self, name, fn, _, ...) D(self, "BindAction") bind(name, fn, 2000, { ... }) end
CAS.methods.BindActionAtPriority = function(self, name, fn, _, priority, ...)
    D(self, "BindActionAtPriority")
    if type(priority) ~= "number" then error("BindActionAtPriority: number expected for the priority", 2) end
    bind(name, fn, priority, { ... })
end
CAS.methods.UnbindAction = function(self, name)
    D(self, "UnbindAction")
    for i = #actions, 1, -1 do
        if actions[i].name == name then table.remove(actions, i) end
    end
end
CAS.methods.UnbindAllActions = function(self) D(self, "UnbindAllActions") table.clear(actions) end
local function info(a) return { inputTypes = table.clone(a.list), priorityLevel = a.priority, stackOrder = table.find(actions, a) } end
CAS.methods.GetBoundActionInfo = function(self, name)
    D(self, "GetBoundActionInfo")
    for _, a in actions do
        if a.name == name then return info(a) end
    end
    return {}
end
CAS.methods.GetAllBoundActionInfo = function(self)
    D(self, "GetAllBoundActionInfo")
    local out = {}
    for _, a in actions do out[a.name] = info(a) end
    return out
end
-- Offer the input to bound actions, front first. True when one of them sank it.
local function runActions(obj)
    for i = #actions, 1, -1 do
        local a = actions[i]
        if a and not (a.ctx and a.ctx.dead) and (a.inputs[obj.KeyCode] or a.inputs[obj.UserInputType]) then
            local result = Enum.ContextActionResult.Sink
            E.start(a.ctx, function() result = a.fn(a.name, obj.UserInputState, obj) or Enum.ContextActionResult.Sink end)
            if result ~= Enum.ContextActionResult.Pass then return true end
        end
    end
    return false
end

---------------------------------------------------------------- UserInputService
local UIS = E.class("UserInputService", "Instance", {
    service = true,
    props = { KeyboardEnabled = true, MouseEnabled = true, TouchEnabled = false, VREnabled = false, AccelerometerEnabled = false, GyroscopeEnabled = false, MouseIconEnabled = true, MouseDeltaSensitivity = 1, MouseBehavior = Enum.MouseBehavior.Default, ModalEnabled = false },
    events = { "InputBegan", "InputEnded", "InputChanged", "JumpRequest", "WindowFocused", "WindowFocusReleased", "GamepadConnected", "GamepadDisconnected", "LastInputTypeChanged", "TextBoxFocused", "TextBoxFocusReleased" },
})
UIS.getters.GamepadEnabled = function() return input.padConnected end
local function padDown(code) return padBit[code] ~= nil and bit32.band(input.pad, bit32.lshift(1, padBit[code])) ~= 0 end
local function enum(v, kind, what)
    local item = E.toEnum(kind, v)
    if not item then error(`{what}: Enum.{kind._name} expected, got {typeOf(v)}`, 3) end
    return item
end
UIS.methods.IsKeyDown = function(self, code)
    D(self, "IsKeyDown")
    code = enum(code, KeyCode, "IsKeyDown")
    return vkOf[code] ~= nil and pl.down(vkOf[code])
end
UIS.methods.IsMouseButtonPressed = function(self, kind)
    D(self, "IsMouseButtonPressed")
    kind = enum(kind, UIT, "IsMouseButtonPressed")
    return mouseVk[kind] ~= nil and pl.down(mouseVk[kind])
end
UIS.methods.IsGamepadButtonDown = function(self, pad, code)
    D(self, "IsGamepadButtonDown")
    return enum(pad, UIT, "IsGamepadButtonDown") == UIT.Gamepad1 and padDown(enum(code, KeyCode, "IsGamepadButtonDown"))
end
UIS.methods.GetMouseLocation = function(self) D(self, "GetMouseLocation") return Vector2.new(input.mouseX, input.mouseY) end
UIS.methods.GetMouseDelta = function(self) D(self, "GetMouseDelta") return input.frameDelta end
UIS.methods.GetLastInputType = function(self) D(self, "GetLastInputType") return input.last end
UIS.methods.GetFocusedTextBox = function(self) D(self, "GetFocusedTextBox") return input.focused end
UIS.methods.GetStringForKeyCode = function(self, code)
    D(self, "GetStringForKeyCode")
    code = enum(code, KeyCode, "GetStringForKeyCode")
    return if #code.Name == 1 then code.Name else (typed[code.Name] or "")
end
UIS.methods.GetGamepadConnected = function(self, pad) D(self, "GetGamepadConnected") return enum(pad, UIT, "GetGamepadConnected") == UIT.Gamepad1 and input.padConnected end
UIS.methods.GetConnectedGamepads = function(self) D(self, "GetConnectedGamepads") return if input.padConnected then { UIT.Gamepad1 } else {} end
UIS.methods.GetNavigationGamepads = function(self) D(self, "GetNavigationGamepads") return if input.padConnected then { UIT.Gamepad1 } else {} end
UIS.methods.GetSupportedGamepadKeyCodes = function(self, pad)
    D(self, "GetSupportedGamepadKeyCodes")
    local out = { KeyCode.Thumbstick1, KeyCode.Thumbstick2 }
    if enum(pad, UIT, "GetSupportedGamepadKeyCodes") ~= UIT.Gamepad1 then return {} end
    for code in padBit do out[#out + 1] = code end
    return out
end
UIS.methods.GetKeysPressed = function(self)
    D(self, "GetKeysPressed")
    local list = {}
    for vk, item in keyOfVk do
        if pl.down(vk) then list[#list + 1] = inputObject(UIT.Keyboard, item, State.Begin) end
    end
    return list
end
UIS.methods.GetMouseButtonsPressed = function(self)
    D(self, "GetMouseButtonsPressed")
    local list = {}
    for vk, kind in mouseType do
        if pl.down(vk) then list[#list + 1] = inputObject(kind, nil, State.Begin, Vector3.new(input.mouseX, input.mouseY - E.guiInset, 0)) end
    end
    return list
end
UIS.methods.GetGamepadState = function(self, pad)
    D(self, "GetGamepadState")
    if enum(pad, UIT, "GetGamepadState") ~= UIT.Gamepad1 then return {} end
    local list = {
        inputObject(UIT.Gamepad1, KeyCode.Thumbstick1, State.Change, Vector3.new(input.lx, input.ly, 0)),
        inputObject(UIT.Gamepad1, KeyCode.Thumbstick2, State.Change, Vector3.new(input.rx, input.ry, 0)),
    }
    for code in padBit do
        local z = if code == KeyCode.ButtonL2 then input.lt elseif code == KeyCode.ButtonR2 then input.rt elseif padDown(code) then 1 else 0
        list[#list + 1] = inputObject(UIT.Gamepad1, code, if padDown(code) then State.Begin else State.End, Vector3.new(0, 0, z))
    end
    return list
end

---------------------------------------------------------------- the player's Mouse
local Mouse = class("Mouse", "Instance", { creatable = false, props = { Icon = "" }, refs = { TargetFilter = "Instance" }, events = { "Button1Down", "Button1Up", "Button2Down", "Button2Up", "Move", "KeyDown", "KeyUp" } })
Mouse.getters.X = function() return input.mouseX end
Mouse.getters.Y = function() return input.mouseY - E.guiInset end
Mouse.getters.ViewSizeX = function() return input.viewW end
Mouse.getters.ViewSizeY = function() return input.viewH - E.guiInset end
Mouse.getters.UnitRay = function() return E.viewportRay(input.mouseX, input.mouseY) end
Mouse.getters.Origin = function()
    local ray = E.viewportRay(input.mouseX, input.mouseY)
    return E.CFrame.lookAlong(ray.Origin, ray.Direction)
end
local function mouseHit(d)
    local ray = E.viewportRay(input.mouseX, input.mouseY)
    local params = nil
    if d.props.TargetFilter then
        params = E.RaycastParams.new()
        params.FilterDescendantsInstances = { d.props.TargetFilter }
    end
    return ray, E.raycast(ray.Origin, ray.Direction * 1000, params)
end
Mouse.getters.Hit = function(_, d)
    local ray, hit = mouseHit(d)
    return E.CFrame.lookAlong(if hit then hit.Position else ray.Origin + ray.Direction * 1000, ray.Direction)
end
Mouse.getters.Target = function(_, d)
    local _, hit = mouseHit(d)
    return if hit then hit.Instance else nil
end
Mouse.getters.TargetSurface = function(_, d)
    local _, hit = mouseHit(d)
    if not hit then return Enum.NormalId.Top end
    local n = hit.Instance.CFrame:VectorToObjectSpace(hit.Normal)
    local ax, ay, az = math.abs(n.X), math.abs(n.Y), math.abs(n.Z)
    if ax >= ay and ax >= az then return if n.X > 0 then Enum.NormalId.Right else Enum.NormalId.Left end
    if ay >= az then return if n.Y > 0 then Enum.NormalId.Top else Enum.NormalId.Bottom end
    return if n.Z > 0 then Enum.NormalId.Back else Enum.NormalId.Front
end

---------------------------------------------------------------- dispatch
-- A key or button went down or up: GUI first, then bound actions, then everyone else.
local function dispatch(obj, began)
    local uis = E.services.UserInputService
    if input.last ~= obj.UserInputType then
        input.last = obj.UserInputType
        emit(uis, "LastInputTypeChanged", obj.UserInputType)
    end
    local processed = false
    local button = mouseVk[obj.UserInputType]
    if button then
        local hits = under(input.mouseX, input.mouseY)
        local target = sinking(hits)
        local n = if button == 0x01 then "1" elseif button == 0x02 then "2" else nil
        if began then
            if input.focused and input.focused ~= target then releaseFocus(false, obj) end
            if target then
                processed = true
                pressed[button] = target
                emit(target, "InputBegan", obj)
                if data[target].flat.isa.GuiButton and n then emit(target, `MouseButton{n}Down`, input.mouseX, input.mouseY - E.guiInset) end
                if data[target].flat.name == "TextBox" and button == 0x01 then focus(target) end
            end
        else
            local was = pressed[button]
            pressed[button] = nil
            if was and not data[was].destroyed then
                processed = true
                emit(was, "InputEnded", obj)
                if data[was].flat.isa.GuiButton and n then
                    emit(was, `MouseButton{n}Up`, input.mouseX, input.mouseY - E.guiInset)
                    if target == was then
                        emit(was, `MouseButton{n}Click`)
                        if n == "1" then emit(was, "Activated", obj, 1) end
                    end
                end
            end
        end
    elseif obj.UserInputType == UIT.Keyboard and input.focused then
        processed = true
        if began then typeKey(input.focused, obj) end
    elseif obj.UserInputType == UIT.Gamepad1 and obj.KeyCode == KeyCode.ButtonA and E.services.GuiService and data[E.services.GuiService].props.SelectedObject then
        -- Gamepad A presses the selected button.
        local selected = data[E.services.GuiService].props.SelectedObject
        if data[selected].flat.isa.GuiButton then
            processed = true
            if not began then
                emit(selected, "MouseButton1Click")
                emit(selected, "Activated", obj, 1)
            end
        end
    end
    if not processed and runActions(obj) then processed = true end
    emit(uis, if began then "InputBegan" else "InputEnded", obj, processed)
    local mouse = E.mouse
    if mouse and not processed then
        if obj.UserInputType == UIT.MouseButton1 then
            emit(mouse, if began then "Button1Down" else "Button1Up")
        elseif obj.UserInputType == UIT.MouseButton2 then
            emit(mouse, if began then "Button2Down" else "Button2Up")
        elseif obj.UserInputType == UIT.Keyboard then
            local name = obj.KeyCode.Name
            emit(mouse, if began then "KeyDown" else "KeyUp", if #name == 1 then string.lower(name) else (typed[name] or name))
        end
    end
    if began and not processed and (obj.KeyCode == KeyCode.Space or obj.KeyCode == KeyCode.ButtonA) then emit(uis, "JumpRequest") end
    for _, hook in E.inputHooks do hook(obj, began, processed) end
end

local was = {}
local axisWas = { 0, 0, 0, 0, 0, 0 }
local first = true
function E.pollInput()
    local uis = E.services.UserInputService
    local ox, oy, w, h, window = pl.view()
    local cx, cy = pl.cursor()
    input.viewX, input.viewY, input.viewW, input.viewH = ox, oy, w, h
    if window ~= input.window then
        if not first then
            emit(uis, "WindowFocusReleased")
            emit(uis, "WindowFocused")
        end
        input.window = window
    end
    local x, y = cx - ox, cy - oy
    local position = Vector3.new(x, y - E.guiInset, 0)
    if first then input.mouseX, input.mouseY = x, y end
    if x ~= input.mouseX or y ~= input.mouseY then
        local delta = Vector3.new(x - input.mouseX, y - input.mouseY, 0)
        input.moved += Vector2.new(delta.X, delta.Y)
        input.mouseX, input.mouseY = x, y
        local move = inputObject(UIT.MouseMovement, nil, State.Change, position, delta)
        local hits = under(x, y)
        local now = {}
        for _, inst in hits do
            now[inst] = true
            if not hovered[inst] then emit(inst, "MouseEnter", x, y - E.guiInset) end
            emit(inst, "MouseMoved", x, y - E.guiInset)
            emit(inst, "InputChanged", move)
        end
        for inst in hovered do
            if not now[inst] and not data[inst].destroyed then emit(inst, "MouseLeave", x, y - E.guiInset) end
        end
        hovered = now
        emit(uis, "InputChanged", move, sinking(hits) ~= nil)
        if E.mouse then emit(E.mouse, "Move") end
    end
    for vk, item in keyOfVk do
        local d = pl.down(vk)
        if d ~= (was[vk] or false) then
            was[vk] = d
            if not first then dispatch(inputObject(UIT.Keyboard, item, if d then State.Begin else State.End), d) end
        end
    end
    for vk, kind in mouseType do
        local d = pl.down(vk)
        if d ~= (was[vk] or false) then
            was[vk] = d
            if not first then dispatch(inputObject(kind, nil, if d then State.Begin else State.End, position), d) end
        end
    end
    local bits, lt, rt, lx, ly, rx, ry, connected = pl.pad()
    if lt > 0.5 then bits = bit32.bor(bits, bit32.lshift(1, 30)) end
    if rt > 0.5 then bits = bit32.bor(bits, bit32.lshift(1, 31)) end
    if connected ~= input.padConnected then
        input.padConnected = connected
        if not first then emit(uis, if connected then "GamepadConnected" else "GamepadDisconnected", UIT.Gamepad1) end
    end
    local before = input.pad
    input.pad, input.lt, input.rt, input.lx, input.ly, input.rx, input.ry = bits, lt, rt, lx, ly, rx, ry
    if bits ~= before and not first then
        for code, bit in padBit do
            local mask = bit32.lshift(1, bit)
            local d = bit32.band(bits, mask) ~= 0
            if d ~= (bit32.band(before, mask) ~= 0) then dispatch(inputObject(UIT.Gamepad1, code, if d then State.Begin else State.End, Vector3.new(0, 0, if d then 1 else 0)), d) end
        end
    end
    local axes = { lt, rt, lx, ly, rx, ry }
    for i = 1, 6 do
        if math.abs(axes[i] - axisWas[i]) > 0.01 then
            axisWas = axes
            emit(uis, "InputChanged", inputObject(UIT.Gamepad1, KeyCode.ButtonL2, State.Change, Vector3.new(0, 0, lt)), false)
            emit(uis, "InputChanged", inputObject(UIT.Gamepad1, KeyCode.ButtonR2, State.Change, Vector3.new(0, 0, rt)), false)
            emit(uis, "InputChanged", inputObject(UIT.Gamepad1, KeyCode.Thumbstick1, State.Change, Vector3.new(lx, ly, 0)), false)
            emit(uis, "InputChanged", inputObject(UIT.Gamepad1, KeyCode.Thumbstick2, State.Change, Vector3.new(rx, ry, 0)), false)
            break
        end
    end
    first = false
end

---------------------------------------------------------------- Padloom extensions: sending input
local function vk(code)
    if type(code) == "number" then return code end
    if type(code) == "string" then code = KeyCode:FromName(code) end
    return vkOf[code]
end
local function point(x, y)
    if typeOf(x) == "Vector2" then x, y = x.X, x.Y end
    if type(x) ~= "number" or type(y) ~= "number" then return end
    pl.move_abs(input.viewX + x, input.viewY + y)
end
local function click(button)
    pl.key(button, true)
    pl.key(button, false)
end
local VIM = E.class("VirtualInputManager", "Instance", { service = true })
VIM.methods.SendKeyEvent = function(self, down, code)
    D(self, "SendKeyEvent")
    local v = vk(code)
    if not v then error("SendKeyEvent: a KeyCode Padloom can send is expected", 2) end
    pl.key(v, down == true)
end
VIM.methods.SendMouseButtonEvent = function(self, x, y, button, down)
    D(self, "SendMouseButtonEvent")
    local v = ({ [0] = 0x01, 0x02, 0x04 })[button]
    if not v then error("SendMouseButtonEvent: button must be 0 (left), 1 (right) or 2 (middle)", 2) end
    point(x, y)
    pl.key(v, down == true)
end
VIM.methods.SendMouseMoveEvent = function(self, x, y) D(self, "SendMouseMoveEvent") point(x, y) end
VIM.methods.SendMouseWheelEvent = function(self, x, y, forward)
    D(self, "SendMouseWheelEvent")
    point(x, y)
    pl.wheel(if forward then 1 else -1)
end
-- VirtualUser clicks where the pointer already is, so it never drags the real cursor away.
local VirtualUser = E.class("VirtualUser", "Instance", { service = true })
VirtualUser.methods.CaptureController = function(self) D(self, "CaptureController") end
VirtualUser.methods.ClickButton1 = function(self) D(self, "ClickButton1") click(0x01) end
VirtualUser.methods.ClickButton2 = function(self) D(self, "ClickButton2") click(0x02) end
VirtualUser.methods.Button1Down = function(self) D(self, "Button1Down") pl.key(0x01, true) end
VirtualUser.methods.Button1Up = function(self) D(self, "Button1Up") pl.key(0x01, false) end
VirtualUser.methods.Button2Down = function(self) D(self, "Button2Down") pl.key(0x02, true) end
VirtualUser.methods.Button2Up = function(self) D(self, "Button2Up") pl.key(0x02, false) end

function G.mouse1press() pl.key(0x01, true) end
function G.mouse1release() pl.key(0x01, false) end
function G.mouse1click() click(0x01) end
function G.mouse2press() pl.key(0x02, true) end
function G.mouse2release() pl.key(0x02, false) end
function G.mouse2click() click(0x02) end
function G.mousemoverel(x, y) pl.move_rel(x, y) end
function G.mousemoveabs(x, y) point(x, y) end
function G.mousescroll(n) pl.wheel(n) end
function G.keypress(code)
    local v = vk(code)
    if not v then error("keypress: a virtual key number or KeyCode expected", 2) end
    pl.key(v, true)
end
function G.keyrelease(code)
    local v = vk(code)
    if not v then error("keyrelease: a virtual key number or KeyCode expected", 2) end
    pl.key(v, false)
end
E.extensions = { "mouse1press", "mouse1release", "mouse1click", "mouse2press", "mouse2release", "mouse2click", "mousemoverel", "mousemoveabs", "mousescroll", "keypress", "keyrelease" }
