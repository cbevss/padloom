-- Padloom emulation, part 2: Enum and the Roblox data types. Values are immutable (frozen),
-- as they are in Roblox.
local E = ...
local typeOf, typed, G = E.typeof, E.typed, E.globals
local sqrt, abs, floor, ceil, sin, cos, atan2, asin, acos, clamp = math.sqrt, math.abs, math.floor, math.ceil, math.sin, math.cos, math.atan2, math.asin, math.acos, math.clamp

local function num(v, what, default)
    if v == nil and default ~= nil then return default end
    if type(v) ~= "number" then error(`{what}: number expected, got {typeOf(v)}`, 3) end
    return v
end
local function want(v, kind, what)
    if typeOf(v) ~= kind then error(`{what}: {kind} expected, got {typeOf(v)}`, 3) end
    return v
end
local function fmt(n) return string.format("%.14g", n) end

---------------------------------------------------------------- Enum
local EnumItem = typed("EnumItem")
function EnumItem:__tostring() return `Enum.{self.EnumType._name}.{self.Name}` end
function EnumItem:IsA(name) return name == self.EnumType._name end
local EnumType = { __type = "Enum" }
function EnumType.__index(t, k)
    local m = EnumType[k]
    if m ~= nil then return m end
    local item = rawget(t, "_items")[k]
    if item then return item end
    error(`{tostring(k)} is not a valid member of "Enum.{rawget(t, "_name")}"`, 2)
end
function EnumType:__tostring() return self._name end
function EnumType:GetEnumItems() return table.clone(self._list) end
function EnumType:FromName(name) return self._items[name] end
function EnumType:FromValue(value) return self._byValue[value] end
local enums = {}
local Enum = setmetatable({}, {
    __type = "Enums",
    __index = function(_, k)
        if k == "GetEnums" then
            return function()
                local l = {}
                for _, e in enums do l[#l + 1] = e end
                table.sort(l, function(a, b) return a._name < b._name end)
                return l
            end
        end
        local e = enums[k]
        if e then return e end
        error(`{tostring(k)} is not a valid member of "Enum" (Padloom emulates the Enums listed in the Emulation reference)`, 2)
    end,
    __newindex = function() error("Enum is read-only", 2) end,
    __tostring = function() return "Enums" end,
})
-- def("Name", { "A", "B" }) numbers from 0; def("Name", { A = 5, ... }) gives explicit values.
local function def(name, items)
    local e = { _name = name, _items = {}, _list = {}, _byValue = {} }
    setmetatable(e, EnumType)
    local function add(itemName, value)
        local item = table.freeze(setmetatable({ Name = itemName, Value = value, EnumType = e }, EnumItem))
        e._items[itemName] = item
        e._list[#e._list + 1] = item
        if e._byValue[value] == nil then e._byValue[value] = item end
    end
    for i, v in ipairs(items) do add(v, i - 1) end
    local named = {}
    for k, v in pairs(items) do
        if type(k) == "string" then named[#named + 1] = { k, v } end
    end
    table.sort(named, function(a, b) return if a[2] == b[2] then a[1] < b[1] else a[2] < b[2] end)
    for _, p in named do add(p[1], p[2]) end
    enums[name] = e
    return e
end
E.enums = enums
-- Accept an EnumItem, its name or its number for a property of this Enum type.
function E.toEnum(enum, v)
    if typeOf(v) == "EnumItem" then return if v.EnumType == enum then v else nil end
    if type(v) == "string" then return enum._items[v] end
    if type(v) == "number" then return enum._byValue[v] end
    return nil
end

def("UserInputState", { "Begin", "Change", "End", "Cancel", "None" })
def("UserInputType", { MouseButton1 = 0, MouseButton2 = 1, MouseButton3 = 2, MouseWheel = 3, MouseMovement = 4, Touch = 7, Keyboard = 8, Focus = 9, Accelerometer = 10, Gyro = 11, Gamepad1 = 12, Gamepad2 = 13, Gamepad3 = 14, Gamepad4 = 15, Gamepad5 = 16, Gamepad6 = 17, Gamepad7 = 18, Gamepad8 = 19, TextInput = 20, InputMethod = 21, None = 22 })
do
    local keys = {
        Unknown = 0, Backspace = 8, Tab = 9, Clear = 12, Return = 13, Pause = 19, Escape = 27, Space = 32, QuotedDouble = 34, Hash = 35, Dollar = 36, Percent = 37, Ampersand = 38,
        Quote = 39, LeftParenthesis = 40, RightParenthesis = 41, Asterisk = 42, Plus = 43, Comma = 44, Minus = 45, Period = 46, Slash = 47,
        Colon = 58, Semicolon = 59, LessThan = 60, Equals = 61, GreaterThan = 62, Question = 63, At = 64, LeftBracket = 91, BackSlash = 92, RightBracket = 93,
        Caret = 94, Underscore = 95, Backquote = 96, LeftCurly = 123, Pipe = 124, RightCurly = 125, Tilde = 126, Delete = 127,
        KeypadPeriod = 266, KeypadDivide = 267, KeypadMultiply = 268, KeypadMinus = 269, KeypadPlus = 270, KeypadEnter = 271, KeypadEquals = 272,
        Up = 273, Down = 274, Right = 275, Left = 276, Insert = 277, Home = 278, End = 279, PageUp = 280, PageDown = 281,
        NumLock = 300, CapsLock = 301, ScrollLock = 302, RightShift = 303, LeftShift = 304, RightControl = 305, LeftControl = 306, RightAlt = 307, LeftAlt = 308,
        RightMeta = 309, LeftMeta = 310, LeftSuper = 311, RightSuper = 312, Mode = 313, Compose = 314, Help = 315, Print = 316, SysReq = 317, Break = 318, Menu = 319, Power = 320,
        ButtonX = 1000, ButtonY = 1001, ButtonA = 1002, ButtonB = 1003, ButtonR1 = 1004, ButtonL1 = 1005, ButtonR2 = 1006, ButtonL2 = 1007, ButtonR3 = 1008, ButtonL3 = 1009,
        ButtonStart = 1010, ButtonSelect = 1011, DPadLeft = 1012, DPadRight = 1013, DPadUp = 1014, DPadDown = 1015, Thumbstick1 = 1016, Thumbstick2 = 1017,
    }
    for i = 0, 25 do keys[string.char(65 + i)] = 97 + i end
    for i, name in { "Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine" } do
        keys[name] = 47 + i
        keys["Keypad" .. name] = 255 + i
    end
    for i = 1, 15 do keys["F" .. i] = 281 + i end
    def("KeyCode", keys)
end
def("ModifierKey", { "Shift", "Ctrl", "Alt", "Meta" })
def("MouseBehavior", { "Default", "LockCenter", "LockCurrentPosition" })
def("Material", { Plastic = 256, SmoothPlastic = 272, Neon = 288, Wood = 512, WoodPlanks = 528, Marble = 784, Basalt = 788, Slate = 800, CrackedLava = 804, Concrete = 816, Limestone = 820, Granite = 832, Pavement = 836, Brick = 848, Pebble = 864, Cobblestone = 880, Rock = 896, Sandstone = 912, CorrodedMetal = 1040, DiamondPlate = 1056, Foil = 1072, Metal = 1088, Grass = 1280, LeafyGrass = 1284, Sand = 1296, Fabric = 1312, Snow = 1328, Mud = 1344, Ground = 1360, Asphalt = 1376, Salt = 1392, Ice = 1536, Glacier = 1552, Glass = 1568, ForceField = 1584, Air = 1792, Water = 2048 })
def("PartType", { "Ball", "Block", "Cylinder", "Wedge", "CornerWedge" })
def("NormalId", { "Right", "Top", "Back", "Left", "Bottom", "Front" })
def("Axis", { "X", "Y", "Z" })
def("SurfaceType", { "Smooth", "Glue", "Weld", "Studs", "Inlet", "Universal", "Hinge", "Motor", "SteppingMotor", "SmoothNoOutlines" })
def("HumanoidStateType", { FallingDown = 0, Ragdoll = 1, GettingUp = 2, Jumping = 3, Swimming = 4, Freefall = 5, Flying = 6, Landed = 7, Running = 8, RunningNoPhysics = 10, StrafingNoPhysics = 11, Climbing = 12, Seated = 13, PlatformStanding = 14, Dead = 15, Physics = 16, None = 18 })
def("HumanoidRigType", { "R6", "R15" })
def("HumanoidDisplayDistanceType", { "Viewer", "Subject", "None" })
def("CameraType", { "Fixed", "Attach", "Watch", "Track", "Follow", "Custom", "Scriptable", "Orbital" })
def("CameraMode", { "Classic", "LockFirstPerson" })
def("EasingStyle", { "Linear", "Sine", "Back", "Quad", "Quart", "Quint", "Bounce", "Elastic", "Exponential", "Circular", "Cubic" })
def("EasingDirection", { "In", "Out", "InOut" })
def("PlaybackState", { "Begin", "Delayed", "Playing", "Paused", "Completed", "Cancelled" })
def("RaycastFilterType", { "Exclude", "Include", Blacklist = 0, Whitelist = 1 })
def("ContextActionResult", { "Sink", "Pass" })
def("ContextActionPriority", { Low = 1000, Medium = 2000, High = 3000 })
def("PathStatus", { "Success", "ClosestNoPath", "ClosestOutOfRange", "FailStartNotEmpty", "FailFinishNotEmpty", "NoPath" })
def("PathWaypointAction", { "Walk", "Jump", "Custom" })
def("TeleportResult", { "Success", "Failure", "GameNotFound", "GameEnded", "GameFull", "Unauthorized", "Flooded", "IsTeleporting" })
def("TeleportState", { "RequestedFromServer", "Started", "WaitingForServer", "Failed", "InProgress" })
def("InfoType", { "Asset", "Product", "GamePass", "Subscription", "Bundle" })
def("ProductPurchaseDecision", { "NotProcessedYet", "PurchaseGranted" })
def("MembershipType", { None = 0, BuildersClub = 1, TurboBuildersClub = 2, OutrageousBuildersClub = 3, Premium = 4 })
def("CreatorType", { "User", "Group" })
def("ChatVersion", { "LegacyChatService", "TextChatService" })
def("TextChatMessageStatus", { Unknown = 1, Success = 2, Sending = 3, TextFilterFailed = 4, Floodchecked = 5, InvalidPrivacySettings = 6, InvalidTextChannelPermissions = 7, MessageTooLong = 8, ModerationTimeout = 9 })
def("VibrationMotor", { "Large", "Small", "LeftTrigger", "RightTrigger", "LeftHand", "RightHand" })
def("CoreGuiType", { "PlayerList", "Health", "Backpack", "Chat", "All", "EmotesMenu", "SelfView", "Captures" })
def("AssetFetchStatus", { "Success", "Failure", "None", "Loading", "TimedOut" })
def("ProximityPromptStyle", { "Default", "Custom" })
def("ProximityPromptExclusivity", { "OnePerButton", "OneGlobally", "AlwaysShow" })
def("ProximityPromptInputType", { "Keyboard", "Gamepad", "Touch" })
def("Font", { "Legacy", "Arial", "ArialBold", "SourceSans", "SourceSansBold", "SourceSansLight", "SourceSansItalic", "Bodoni", "Garamond", "Cartoon", "Code", "Highway", "SciFi", "Arcade", "Fantasy", "Antique", "SourceSansSemibold", "Gotham", "GothamMedium", "GothamBold", "GothamBlack" })
def("FontWeight", { Thin = 100, ExtraLight = 200, Light = 300, Regular = 400, Medium = 500, SemiBold = 600, Bold = 700, ExtraBold = 800, Heavy = 900 })
def("FontStyle", { "Normal", "Italic" })
def("TextXAlignment", { Left = 0, Right = 1, Center = 2 })
def("TextYAlignment", { "Top", "Center", "Bottom" })
def("ZIndexBehavior", { "Global", "Sibling" })
def("AutomaticSize", { "None", "X", "Y", "XY" })
def("ScaleType", { "Stretch", "Slice", "Tile", "Fit", "Crop" })
def("SortOrder", { "Name", "Custom", "LayoutOrder" })
def("ThumbnailType", { "HeadShot", "AvatarBust", "AvatarThumbnail" })
def("ThumbnailSize", { "Size48x48", "Size180x180", "Size420x420", "Size60x60", "Size100x100", "Size150x150", "Size352x352" })
def("RunContext", { "Legacy", "Server", "Client", "Plugin" })
def("RenderPriority", { First = 0, Input = 100, Camera = 200, Character = 300, Last = 2000 })
def("SortDirection", { "Ascending", "Descending" })
def("CameraPanMode", { "Classic", "EdgeBump" })
def("ScreenInsets", { "None", "DeviceSafeInsets", "CoreUISafeInsets", "TopbarSafeInsets" })
G.Enum = Enum
E.Enum = Enum

---------------------------------------------------------------- vectors
local Vector3 = typed("Vector3")
local function v3(x, y, z) return table.freeze(setmetatable({ X = x, Y = y, Z = z }, Vector3)) end
local Vector2 = typed("Vector2")
local function v2(x, y) return table.freeze(setmetatable({ X = x, Y = y }, Vector2)) end
E.v3, E.v2 = v3, v2

local function v3arg(v, what)
    if typeOf(v) ~= "Vector3" then error(`{what}: Vector3 expected, got {typeOf(v)}`, 3) end
    return v
end
function Vector3.new(x, y, z) return v3(num(x, "Vector3.new", 0), num(y, "Vector3.new", 0), num(z, "Vector3.new", 0)) end
function Vector3.__index(v, k)
    if k == "Magnitude" then return sqrt(v.X * v.X + v.Y * v.Y + v.Z * v.Z) end
    if k == "Unit" then
        local m = sqrt(v.X * v.X + v.Y * v.Y + v.Z * v.Z)
        return v3(v.X / m, v.Y / m, v.Z / m)
    end
    if k == "x" then return v.X elseif k == "y" then return v.Y elseif k == "z" then return v.Z end
    local m = rawget(Vector3, k)
    if m ~= nil then return m end
    error(`{tostring(k)} is not a valid member of Vector3`, 2)
end
function Vector3.__add(a, b) v3arg(a, "Vector3 +") v3arg(b, "Vector3 +") return v3(a.X + b.X, a.Y + b.Y, a.Z + b.Z) end
function Vector3.__sub(a, b) v3arg(a, "Vector3 -") v3arg(b, "Vector3 -") return v3(a.X - b.X, a.Y - b.Y, a.Z - b.Z) end
function Vector3.__mul(a, b)
    if type(a) == "number" then return v3(a * b.X, a * b.Y, a * b.Z) end
    if type(b) == "number" then return v3(a.X * b, a.Y * b, a.Z * b) end
    v3arg(b, "Vector3 *")
    return v3(a.X * b.X, a.Y * b.Y, a.Z * b.Z)
end
function Vector3.__div(a, b)
    if type(a) == "number" then return v3(a / b.X, a / b.Y, a / b.Z) end
    if type(b) == "number" then return v3(a.X / b, a.Y / b, a.Z / b) end
    v3arg(b, "Vector3 /")
    return v3(a.X / b.X, a.Y / b.Y, a.Z / b.Z)
end
function Vector3.__idiv(a, b)
    if type(b) == "number" then return v3(a.X // b, a.Y // b, a.Z // b) end
    v3arg(b, "Vector3 //")
    return v3(a.X // b.X, a.Y // b.Y, a.Z // b.Z)
end
function Vector3.__unm(a) return v3(-a.X, -a.Y, -a.Z) end
function Vector3.__eq(a, b) return a.X == b.X and a.Y == b.Y and a.Z == b.Z end
function Vector3.__tostring(a) return `{fmt(a.X)}, {fmt(a.Y)}, {fmt(a.Z)}` end
function Vector3.Dot(a, b) v3arg(b, "Dot") return a.X * b.X + a.Y * b.Y + a.Z * b.Z end
function Vector3.Cross(a, b) v3arg(b, "Cross") return v3(a.Y * b.Z - a.Z * b.Y, a.Z * b.X - a.X * b.Z, a.X * b.Y - a.Y * b.X) end
function Vector3.Lerp(a, b, t) v3arg(b, "Lerp") return v3(a.X + (b.X - a.X) * t, a.Y + (b.Y - a.Y) * t, a.Z + (b.Z - a.Z) * t) end
function Vector3.FuzzyEq(a, b, eps)
    eps = eps or 1e-5
    return abs(a.X - b.X) <= eps and abs(a.Y - b.Y) <= eps and abs(a.Z - b.Z) <= eps
end
function Vector3.Abs(a) return v3(abs(a.X), abs(a.Y), abs(a.Z)) end
function Vector3.Ceil(a) return v3(ceil(a.X), ceil(a.Y), ceil(a.Z)) end
function Vector3.Floor(a) return v3(floor(a.X), floor(a.Y), floor(a.Z)) end
function Vector3.Sign(a) return v3(math.sign(a.X), math.sign(a.Y), math.sign(a.Z)) end
function Vector3.Max(a, ...)
    local x, y, z = a.X, a.Y, a.Z
    for _, b in { ... } do x, y, z = math.max(x, b.X), math.max(y, b.Y), math.max(z, b.Z) end
    return v3(x, y, z)
end
function Vector3.Min(a, ...)
    local x, y, z = a.X, a.Y, a.Z
    for _, b in { ... } do x, y, z = math.min(x, b.X), math.min(y, b.Y), math.min(z, b.Z) end
    return v3(x, y, z)
end
function Vector3.Angle(a, b, axis)
    local angle = atan2(a:Cross(b).Magnitude, a:Dot(b))
    if axis and a:Cross(b):Dot(axis) < 0 then angle = -angle end
    return angle
end
Vector3.zero, Vector3.one = v3(0, 0, 0), v3(1, 1, 1)
Vector3.xAxis, Vector3.yAxis, Vector3.zAxis = v3(1, 0, 0), v3(0, 1, 0), v3(0, 0, 1)
local normals = { Right = v3(1, 0, 0), Top = v3(0, 1, 0), Back = v3(0, 0, 1), Left = v3(-1, 0, 0), Bottom = v3(0, -1, 0), Front = v3(0, 0, -1) }
function Vector3.FromNormalId(id) return normals[want(id, "EnumItem", "Vector3.FromNormalId").Name] end
function Vector3.FromAxis(axis) return ({ X = Vector3.xAxis, Y = Vector3.yAxis, Z = Vector3.zAxis })[want(axis, "EnumItem", "Vector3.FromAxis").Name] end
Vector3.fromNormalId, Vector3.fromAxis = Vector3.FromNormalId, Vector3.FromAxis

function Vector2.new(x, y) return v2(num(x, "Vector2.new", 0), num(y, "Vector2.new", 0)) end
function Vector2.__index(v, k)
    if k == "Magnitude" then return sqrt(v.X * v.X + v.Y * v.Y) end
    if k == "Unit" then
        local m = sqrt(v.X * v.X + v.Y * v.Y)
        return v2(v.X / m, v.Y / m)
    end
    if k == "x" then return v.X elseif k == "y" then return v.Y end
    local m = rawget(Vector2, k)
    if m ~= nil then return m end
    error(`{tostring(k)} is not a valid member of Vector2`, 2)
end
function Vector2.__add(a, b) want(a, "Vector2", "Vector2 +") want(b, "Vector2", "Vector2 +") return v2(a.X + b.X, a.Y + b.Y) end
function Vector2.__sub(a, b) want(a, "Vector2", "Vector2 -") want(b, "Vector2", "Vector2 -") return v2(a.X - b.X, a.Y - b.Y) end
function Vector2.__mul(a, b)
    if type(a) == "number" then return v2(a * b.X, a * b.Y) end
    if type(b) == "number" then return v2(a.X * b, a.Y * b) end
    return v2(a.X * b.X, a.Y * b.Y)
end
function Vector2.__div(a, b)
    if type(a) == "number" then return v2(a / b.X, a / b.Y) end
    if type(b) == "number" then return v2(a.X / b, a.Y / b) end
    return v2(a.X / b.X, a.Y / b.Y)
end
function Vector2.__unm(a) return v2(-a.X, -a.Y) end
function Vector2.__eq(a, b) return a.X == b.X and a.Y == b.Y end
function Vector2.__tostring(a) return `{fmt(a.X)}, {fmt(a.Y)}` end
function Vector2.Dot(a, b) return a.X * b.X + a.Y * b.Y end
function Vector2.Cross(a, b) return a.X * b.Y - a.Y * b.X end
function Vector2.Lerp(a, b, t) return v2(a.X + (b.X - a.X) * t, a.Y + (b.Y - a.Y) * t) end
function Vector2.FuzzyEq(a, b, eps)
    eps = eps or 1e-5
    return abs(a.X - b.X) <= eps and abs(a.Y - b.Y) <= eps
end
function Vector2.Abs(a) return v2(abs(a.X), abs(a.Y)) end
function Vector2.Ceil(a) return v2(ceil(a.X), ceil(a.Y)) end
function Vector2.Floor(a) return v2(floor(a.X), floor(a.Y)) end
function Vector2.Sign(a) return v2(math.sign(a.X), math.sign(a.Y)) end
function Vector2.Max(a, ...)
    local x, y = a.X, a.Y
    for _, b in { ... } do x, y = math.max(x, b.X), math.max(y, b.Y) end
    return v2(x, y)
end
function Vector2.Min(a, ...)
    local x, y = a.X, a.Y
    for _, b in { ... } do x, y = math.min(x, b.X), math.min(y, b.Y) end
    return v2(x, y)
end
function Vector2.Angle(a, b, signed)
    local angle = atan2(a.X * b.Y - a.Y * b.X, a.X * b.X + a.Y * b.Y)
    return if signed then angle else abs(angle)
end
Vector2.zero, Vector2.one, Vector2.xAxis, Vector2.yAxis = v2(0, 0), v2(1, 1), v2(1, 0), v2(0, 1)

-- Whole-number vectors: components wrap to signed 16 bit like the real ones.
local function i16(n)
    n = (if n >= 0 then floor(n) else ceil(n)) % 65536
    return if n >= 32768 then n - 65536 else n
end
local function intVector(name, keys)
    local T = typed(name)
    local function new(...)
        local v = {}
        for i, k in keys do v[k] = i16(num((select(i, ...)), name .. ".new", 0)) end
        return table.freeze(setmetatable(v, T))
    end
    local function map(a, b, f)
        local out = {}
        for i, k in keys do out[i] = f(if type(a) == "number" then a else a[k], if type(b) == "number" then b else b[k]) end
        return new(table.unpack(out))
    end
    T.new = new
    T.__add = function(a, b) return map(a, b, function(x, y) return x + y end) end
    T.__sub = function(a, b) return map(a, b, function(x, y) return x - y end) end
    T.__mul = function(a, b) return map(a, b, function(x, y) return x * y end) end
    T.__div = function(a, b) return map(a, b, function(x, y) return x / y end) end
    T.__unm = function(a) return map(a, 0, function(x) return -x end) end
    T.__eq = function(a, b)
        for _, k in keys do
            if a[k] ~= b[k] then return false end
        end
        return true
    end
    T.__tostring = function(a)
        local t = {}
        for i, k in keys do t[i] = fmt(a[k]) end
        return table.concat(t, ", ")
    end
    return T
end
local Vector2int16 = intVector("Vector2int16", { "X", "Y" })
local Vector3int16 = intVector("Vector3int16", { "X", "Y", "Z" })

---------------------------------------------------------------- CFrame
-- Position plus a 3x3 rotation matrix, row major: m[1..9] = R00 R01 R02 R10 ... R22.
local CFrame = typed("CFrame")
local function cf(x, y, z, m) return table.freeze(setmetatable({ X = x, Y = y, Z = z, _m = if table.isfrozen(m) then m else table.freeze(m) }, CFrame)) end
local IDENTITY = { 1, 0, 0, 0, 1, 0, 0, 0, 1 }
local function mmul(a, b)
    return {
        a[1] * b[1] + a[2] * b[4] + a[3] * b[7], a[1] * b[2] + a[2] * b[5] + a[3] * b[8], a[1] * b[3] + a[2] * b[6] + a[3] * b[9],
        a[4] * b[1] + a[5] * b[4] + a[6] * b[7], a[4] * b[2] + a[5] * b[5] + a[6] * b[8], a[4] * b[3] + a[5] * b[6] + a[6] * b[9],
        a[7] * b[1] + a[8] * b[4] + a[9] * b[7], a[7] * b[2] + a[8] * b[5] + a[9] * b[8], a[7] * b[3] + a[8] * b[6] + a[9] * b[9],
    }
end
local function rotX(a) local c, s = cos(a), sin(a) return { 1, 0, 0, 0, c, -s, 0, s, c } end
local function rotY(a) local c, s = cos(a), sin(a) return { c, 0, s, 0, 1, 0, -s, 0, c } end
local function rotZ(a) local c, s = cos(a), sin(a) return { c, -s, 0, s, c, 0, 0, 0, 1 } end
local function fromQuat(x, y, z, qx, qy, qz, qw)
    local n = sqrt(qx * qx + qy * qy + qz * qz + qw * qw)
    if n == 0 then return cf(x, y, z, IDENTITY) end
    qx, qy, qz, qw = qx / n, qy / n, qz / n, qw / n
    return cf(x, y, z, {
        1 - 2 * (qy * qy + qz * qz), 2 * (qx * qy - qz * qw), 2 * (qx * qz + qy * qw),
        2 * (qx * qy + qz * qw), 1 - 2 * (qx * qx + qz * qz), 2 * (qy * qz - qx * qw),
        2 * (qx * qz - qy * qw), 2 * (qy * qz + qx * qw), 1 - 2 * (qx * qx + qy * qy),
    })
end
local function toQuat(m)
    local trace = m[1] + m[5] + m[9]
    if trace > 0 then
        local s = sqrt(trace + 1) * 2
        return (m[8] - m[6]) / s, (m[3] - m[7]) / s, (m[4] - m[2]) / s, s / 4
    elseif m[1] > m[5] and m[1] > m[9] then
        local s = sqrt(1 + m[1] - m[5] - m[9]) * 2
        return s / 4, (m[2] + m[4]) / s, (m[3] + m[7]) / s, (m[8] - m[6]) / s
    elseif m[5] > m[9] then
        local s = sqrt(1 + m[5] - m[1] - m[9]) * 2
        return (m[2] + m[4]) / s, s / 4, (m[6] + m[8]) / s, (m[3] - m[7]) / s
    end
    local s = sqrt(1 + m[9] - m[1] - m[5]) * 2
    return (m[3] + m[7]) / s, (m[6] + m[8]) / s, s / 4, (m[4] - m[2]) / s
end
-- Columns right, up, back.
local function fromColumns(pos, r, u, b)
    return cf(pos.X, pos.Y, pos.Z, { r.X, u.X, b.X, r.Y, u.Y, b.Y, r.Z, u.Z, b.Z })
end
local function lookAlong(at, dir, up)
    up = up or Vector3.yAxis
    if dir.Magnitude == 0 then return cf(at.X, at.Y, at.Z, IDENTITY) end
    local look = dir.Unit
    local right = look:Cross(up)
    if right.Magnitude < 1e-6 then
        -- Looking straight along the up vector: pick the axis Roblox picks.
        right = if look.Y > 0 then look:Cross(v3(0, 0, 1)) else look:Cross(v3(0, 0, -1))
        if right.Magnitude < 1e-6 then right = Vector3.xAxis end
    end
    right = right.Unit
    return fromColumns(at, right, right:Cross(look), -look)
end
function CFrame.new(...)
    local n = select("#", ...)
    local a, b = ...
    if n == 0 then return cf(0, 0, 0, IDENTITY) end
    if n == 1 then
        v3arg(a, "CFrame.new")
        return cf(a.X, a.Y, a.Z, IDENTITY)
    elseif n == 2 then
        v3arg(a, "CFrame.new") v3arg(b, "CFrame.new")
        return lookAlong(a, b - a)
    elseif n == 3 then
        return cf(num(a, "CFrame.new"), num(b, "CFrame.new"), num((select(3, ...)), "CFrame.new"), IDENTITY)
    elseif n == 7 then
        return fromQuat(...)
    elseif n == 12 then
        local t = { ... }
        for i = 1, 12 do num(t[i], "CFrame.new") end
        return cf(t[1], t[2], t[3], { t[4], t[5], t[6], t[7], t[8], t[9], t[10], t[11], t[12] })
    end
    error("CFrame.new: expected 0, 1, 2, 3, 7 or 12 arguments, got " .. n, 2)
end
function CFrame.lookAt(at, target, up) v3arg(at, "CFrame.lookAt") v3arg(target, "CFrame.lookAt") return lookAlong(at, target - at, up) end
function CFrame.lookAlong(at, dir, up) v3arg(at, "CFrame.lookAlong") v3arg(dir, "CFrame.lookAlong") return lookAlong(at, dir, up) end
function CFrame.fromEulerAnglesXYZ(rx, ry, rz) return cf(0, 0, 0, mmul(mmul(rotX(num(rx, "CFrame.Angles")), rotY(num(ry, "CFrame.Angles"))), rotZ(num(rz, "CFrame.Angles")))) end
function CFrame.fromEulerAnglesYXZ(rx, ry, rz) return cf(0, 0, 0, mmul(mmul(rotY(num(ry, "CFrame.fromOrientation")), rotX(num(rx, "CFrame.fromOrientation"))), rotZ(num(rz, "CFrame.fromOrientation")))) end
CFrame.Angles, CFrame.fromOrientation = CFrame.fromEulerAnglesXYZ, CFrame.fromEulerAnglesYXZ
function CFrame.fromAxisAngle(axis, angle)
    v3arg(axis, "CFrame.fromAxisAngle")
    local u = axis.Unit
    local s = sin(angle / 2)
    return fromQuat(0, 0, 0, u.X * s, u.Y * s, u.Z * s, cos(angle / 2))
end
function CFrame.fromMatrix(pos, vx, vy, vz)
    v3arg(pos, "CFrame.fromMatrix") v3arg(vx, "CFrame.fromMatrix") v3arg(vy, "CFrame.fromMatrix")
    return fromColumns(pos, vx, vy, vz or vx:Cross(vy).Unit)
end
function CFrame.__index(c, k)
    local m = rawget(c, "_m")
    if k == "Position" or k == "p" then return v3(c.X, c.Y, c.Z) end
    if k == "Rotation" then return cf(0, 0, 0, m) end
    if k == "LookVector" then return v3(-m[3], -m[6], -m[9]) end
    if k == "RightVector" or k == "XVector" then return v3(m[1], m[4], m[7]) end
    if k == "UpVector" or k == "YVector" then return v3(m[2], m[5], m[8]) end
    if k == "ZVector" then return v3(m[3], m[6], m[9]) end
    local f = rawget(CFrame, k)
    if f ~= nil then return f end
    error(`{tostring(k)} is not a valid member of CFrame`, 2)
end
function CFrame.__mul(a, b)
    if typeOf(a) ~= "CFrame" then error("CFrame *: CFrame expected on the left, got " .. typeOf(a), 2) end
    local m = a._m
    local t = typeOf(b)
    if t == "Vector3" then
        return v3(a.X + m[1] * b.X + m[2] * b.Y + m[3] * b.Z, a.Y + m[4] * b.X + m[5] * b.Y + m[6] * b.Z, a.Z + m[7] * b.X + m[8] * b.Y + m[9] * b.Z)
    elseif t == "CFrame" then
        return cf(a.X + m[1] * b.X + m[2] * b.Y + m[3] * b.Z, a.Y + m[4] * b.X + m[5] * b.Y + m[6] * b.Z, a.Z + m[7] * b.X + m[8] * b.Y + m[9] * b.Z, mmul(m, b._m))
    end
    error("CFrame *: CFrame or Vector3 expected, got " .. t, 2)
end
function CFrame.__add(a, b) v3arg(b, "CFrame +") return cf(a.X + b.X, a.Y + b.Y, a.Z + b.Z, a._m) end
function CFrame.__sub(a, b) v3arg(b, "CFrame -") return cf(a.X - b.X, a.Y - b.Y, a.Z - b.Z, a._m) end
function CFrame.__eq(a, b)
    if a.X ~= b.X or a.Y ~= b.Y or a.Z ~= b.Z then return false end
    for i = 1, 9 do
        if a._m[i] ~= b._m[i] then return false end
    end
    return true
end
function CFrame.__tostring(c)
    local t = { fmt(c.X), fmt(c.Y), fmt(c.Z) }
    for i = 1, 9 do t[#t + 1] = fmt(c._m[i]) end
    return table.concat(t, ", ")
end
function CFrame.Inverse(c)
    local m = c._m
    local t = { m[1], m[4], m[7], m[2], m[5], m[8], m[3], m[6], m[9] }
    return cf(-(t[1] * c.X + t[2] * c.Y + t[3] * c.Z), -(t[4] * c.X + t[5] * c.Y + t[6] * c.Z), -(t[7] * c.X + t[8] * c.Y + t[9] * c.Z), t)
end
function CFrame.Lerp(a, b, t)
    want(b, "CFrame", "CFrame:Lerp")
    local ax, ay, az, aw = toQuat(a._m)
    local bx, by, bz, bw = toQuat(b._m)
    local dot = ax * bx + ay * by + az * bz + aw * bw
    if dot < 0 then bx, by, bz, bw, dot = -bx, -by, -bz, -bw, -dot end
    local wa, wb
    if dot > 0.9995 then
        wa, wb = 1 - t, t
    else
        local theta = acos(dot)
        wa, wb = sin((1 - t) * theta) / sin(theta), sin(t * theta) / sin(theta)
    end
    return fromQuat(a.X + (b.X - a.X) * t, a.Y + (b.Y - a.Y) * t, a.Z + (b.Z - a.Z) * t, ax * wa + bx * wb, ay * wa + by * wb, az * wa + bz * wb, aw * wa + bw * wb)
end
function CFrame.Orthonormalize(c)
    local x, y, z, w = toQuat(c._m)
    return fromQuat(c.X, c.Y, c.Z, x, y, z, w)
end
function CFrame.ToWorldSpace(a, b) return a * b end
function CFrame.ToObjectSpace(a, b) return a:Inverse() * b end
function CFrame.PointToWorldSpace(a, p) return a * p end
function CFrame.PointToObjectSpace(a, p) return a:Inverse() * p end
function CFrame.VectorToWorldSpace(a, v) return a.Rotation * v end
function CFrame.VectorToObjectSpace(a, v) return a.Rotation:Inverse() * v end
function CFrame.GetComponents(c) return c.X, c.Y, c.Z, table.unpack(c._m) end
CFrame.components = CFrame.GetComponents
function CFrame.ToEulerAnglesXYZ(c)
    local m = c._m
    if abs(m[3]) < 0.99999 then return atan2(-m[6], m[9]), asin(m[3]), atan2(-m[2], m[1]) end
    return atan2(m[8], m[5]), asin(clamp(m[3], -1, 1)), 0
end
function CFrame.ToEulerAnglesYXZ(c)
    local m = c._m
    if abs(m[6]) < 0.99999 then return asin(-m[6]), atan2(m[3], m[9]), atan2(m[4], m[5]) end
    return asin(clamp(-m[6], -1, 1)), atan2(-m[7], m[1]), 0
end
CFrame.ToOrientation = CFrame.ToEulerAnglesYXZ
function CFrame.ToAxisAngle(c)
    local x, y, z, w = toQuat(c._m)
    local s = sqrt(x * x + y * y + z * z)
    if s < 1e-9 then return v3(1, 0, 0), 0 end
    return v3(x / s, y / s, z / s), 2 * atan2(s, w)
end
function CFrame.FuzzyEq(a, b, eps)
    eps = eps or 1e-5
    if abs(a.X - b.X) > eps or abs(a.Y - b.Y) > eps or abs(a.Z - b.Z) > eps then return false end
    for i = 1, 9 do
        if abs(a._m[i] - b._m[i]) > eps then return false end
    end
    return true
end
CFrame.identity = cf(0, 0, 0, IDENTITY)
E.cf = cf

---------------------------------------------------------------- colours
local Color3 = typed("Color3")
local function c3(r, g, b) return table.freeze(setmetatable({ R = r, G = g, B = b }, Color3)) end
function Color3.new(r, g, b) return c3(num(r, "Color3.new", 0), num(g, "Color3.new", 0), num(b, "Color3.new", 0)) end
function Color3.fromRGB(r, g, b) return c3(num(r, "Color3.fromRGB", 0) / 255, num(g, "Color3.fromRGB", 0) / 255, num(b, "Color3.fromRGB", 0) / 255) end
function Color3.fromHSV(h, s, v)
    num(h, "Color3.fromHSV") num(s, "Color3.fromHSV") num(v, "Color3.fromHSV")
    if s <= 0 then return c3(v, v, v) end
    local i = floor(h * 6)
    local f = h * 6 - i
    local p, q, t = v * (1 - s), v * (1 - f * s), v * (1 - (1 - f) * s)
    i %= 6
    if i == 0 then return c3(v, t, p) elseif i == 1 then return c3(q, v, p) elseif i == 2 then return c3(p, v, t) elseif i == 3 then return c3(p, q, v) elseif i == 4 then return c3(t, p, v) end
    return c3(v, p, q)
end
function Color3.fromHex(hex)
    if type(hex) ~= "string" then error("Color3.fromHex: string expected", 2) end
    local h = string.gsub(hex, "^#", "")
    if #h == 3 then h = string.gsub(h, ".", "%0%0") end
    local r, g, b = tonumber(string.sub(h, 1, 2), 16), tonumber(string.sub(h, 3, 4), 16), tonumber(string.sub(h, 5, 6), 16)
    if #h ~= 6 or not (r and g and b) then error(`Color3.fromHex: "{hex}" is not a hex colour`, 2) end
    return c3(r / 255, g / 255, b / 255)
end
function Color3.__index(c, k)
    if k == "r" then return c.R elseif k == "g" then return c.G elseif k == "b" then return c.B end
    local m = rawget(Color3, k)
    if m ~= nil then return m end
    error(`{tostring(k)} is not a valid member of Color3`, 2)
end
function Color3.__eq(a, b) return a.R == b.R and a.G == b.G and a.B == b.B end
function Color3.__tostring(c) return `{fmt(c.R)}, {fmt(c.G)}, {fmt(c.B)}` end
function Color3.Lerp(a, b, t) want(b, "Color3", "Color3:Lerp") return c3(a.R + (b.R - a.R) * t, a.G + (b.G - a.G) * t, a.B + (b.B - a.B) * t) end
function Color3.ToHSV(c)
    local max, min = math.max(c.R, c.G, c.B), math.min(c.R, c.G, c.B)
    local d = max - min
    local h = 0
    if d > 0 then
        if max == c.R then h = ((c.G - c.B) / d) % 6 elseif max == c.G then h = (c.B - c.R) / d + 2 else h = (c.R - c.G) / d + 4 end
        h /= 6
    end
    return h, if max == 0 then 0 else d / max, max
end
function Color3.ToHex(c) return string.format("%02x%02x%02x", floor(clamp(c.R, 0, 1) * 255 + 0.5), floor(clamp(c.G, 0, 1) * 255 + 0.5), floor(clamp(c.B, 0, 1) * 255 + 0.5)) end
Color3.toHSV = function(c) return c:ToHSV() end

-- A part of the Roblox palette: the colours scripts name most. Others are not emulated.
local BrickColor = typed("BrickColor")
local palette, byName, byNumber = {}, {}, {}
for _, p in {
    { 1, "White", 242, 243, 243 }, { 5, "Brick yellow", 215, 197, 154 }, { 18, "Nougat", 204, 142, 105 }, { 21, "Bright red", 196, 40, 28 }, { 23, "Bright blue", 13, 105, 172 },
    { 24, "Bright yellow", 245, 205, 48 }, { 26, "Black", 27, 42, 53 }, { 28, "Dark green", 40, 127, 71 }, { 37, "Bright green", 75, 151, 75 }, { 104, "Bright violet", 107, 50, 124 },
    { 106, "Bright orange", 218, 133, 65 }, { 135, "Sand blue", 116, 134, 157 }, { 141, "Earth green", 39, 70, 45 }, { 192, "Reddish brown", 105, 64, 40 }, { 194, "Medium stone grey", 163, 162, 165 },
    { 199, "Dark stone grey", 99, 95, 98 }, { 208, "Light stone grey", 229, 228, 223 }, { 217, "Brown", 124, 92, 70 }, { 1001, "Institutional white", 248, 248, 248 }, { 1002, "Mid gray", 205, 205, 205 },
    { 1003, "Really black", 17, 17, 17 }, { 1004, "Really red", 255, 0, 0 }, { 1005, "Deep orange", 255, 176, 0 }, { 1009, "New Yeller", 255, 255, 0 }, { 1010, "Really blue", 0, 0, 255 },
    { 1011, "Navy blue", 0, 32, 96 }, { 1020, "Lime green", 0, 255, 0 }, { 1032, "Hot pink", 255, 0, 191 },
} do
    local color = c3(p[3] / 255, p[4] / 255, p[5] / 255)
    local bc = table.freeze(setmetatable({ Number = p[1], Name = p[2], Color = color, r = color.R, g = color.G, b = color.B }, BrickColor))
    palette[#palette + 1] = bc
    byName[p[2]], byNumber[p[1]] = bc, bc
end
local function nearest(r, g, b)
    local best, bestD
    for _, bc in palette do
        local d = (bc.r - r) ^ 2 + (bc.g - g) ^ 2 + (bc.b - b) ^ 2
        if not bestD or d < bestD then best, bestD = bc, d end
    end
    return best
end
function BrickColor.new(a, g, b)
    local t = typeOf(a)
    if t == "string" then
        return byName[a] or byName["Medium stone grey"]
    elseif t == "number" and g == nil then
        return byNumber[a] or byName["Medium stone grey"]
    elseif t == "number" then
        return nearest(a, num(g, "BrickColor.new"), num(b, "BrickColor.new"))
    elseif t == "Color3" then
        return nearest(a.R, a.G, a.B)
    end
    error("BrickColor.new: name, number, r g b or Color3 expected, got " .. t, 2)
end
function BrickColor.palette(i) return palette[(num(i, "BrickColor.palette") % #palette) + 1] end
function BrickColor.Random() return palette[math.random(#palette)] end
BrickColor.random = BrickColor.Random
function BrickColor.White() return byName["White"] end
function BrickColor.Gray() return byName["Medium stone grey"] end
function BrickColor.DarkGray() return byName["Dark stone grey"] end
function BrickColor.Black() return byName["Black"] end
function BrickColor.Red() return byName["Bright red"] end
function BrickColor.Yellow() return byName["Bright yellow"] end
function BrickColor.Green() return byName["Dark green"] end
function BrickColor.Blue() return byName["Bright blue"] end
function BrickColor:__tostring() return self.Name end

---------------------------------------------------------------- UDim, UDim2, Rect
local UDim = typed("UDim")
local function ud(scale, offset) return table.freeze(setmetatable({ Scale = scale, Offset = offset }, UDim)) end
function UDim.new(scale, offset) return ud(num(scale, "UDim.new", 0), num(offset, "UDim.new", 0)) end
function UDim.__add(a, b) return ud(a.Scale + b.Scale, a.Offset + b.Offset) end
function UDim.__sub(a, b) return ud(a.Scale - b.Scale, a.Offset - b.Offset) end
function UDim.__unm(a) return ud(-a.Scale, -a.Offset) end
function UDim.__eq(a, b) return a.Scale == b.Scale and a.Offset == b.Offset end
function UDim.__tostring(a) return `{fmt(a.Scale)}, {fmt(a.Offset)}` end

local UDim2 = typed("UDim2")
local function ud2(x, y) return table.freeze(setmetatable({ X = x, Y = y, Width = x, Height = y }, UDim2)) end
function UDim2.new(a, b, c, d)
    if typeOf(a) == "UDim" then return ud2(a, want(b, "UDim", "UDim2.new")) end
    return ud2(ud(num(a, "UDim2.new", 0), num(b, "UDim2.new", 0)), ud(num(c, "UDim2.new", 0), num(d, "UDim2.new", 0)))
end
function UDim2.fromScale(x, y) return ud2(ud(num(x, "UDim2.fromScale"), 0), ud(num(y, "UDim2.fromScale"), 0)) end
function UDim2.fromOffset(x, y) return ud2(ud(0, num(x, "UDim2.fromOffset")), ud(0, num(y, "UDim2.fromOffset"))) end
function UDim2.__add(a, b) return ud2(a.X + b.X, a.Y + b.Y) end
function UDim2.__sub(a, b) return ud2(a.X - b.X, a.Y - b.Y) end
function UDim2.__unm(a) return ud2(-a.X, -a.Y) end
function UDim2.__eq(a, b) return a.X == b.X and a.Y == b.Y end
function UDim2.__tostring(a) return `\{{tostring(a.X)}}, \{{tostring(a.Y)}}` end
function UDim2.Lerp(a, b, t)
    want(b, "UDim2", "UDim2:Lerp")
    local function l(p, q) return p + (q - p) * t end
    return ud2(ud(l(a.X.Scale, b.X.Scale), l(a.X.Offset, b.X.Offset)), ud(l(a.Y.Scale, b.Y.Scale), l(a.Y.Offset, b.Y.Offset)))
end

local Rect = typed("Rect")
function Rect.new(a, b, c, d)
    local min, max
    if typeOf(a) == "Vector2" then min, max = a, want(b, "Vector2", "Rect.new") else min, max = v2(num(a, "Rect.new", 0), num(b, "Rect.new", 0)), v2(num(c, "Rect.new", 0), num(d, "Rect.new", 0)) end
    return table.freeze(setmetatable({ Min = min, Max = max, Width = max.X - min.X, Height = max.Y - min.Y }, Rect))
end
function Rect.__eq(a, b) return a.Min == b.Min and a.Max == b.Max end
function Rect.__tostring(a) return `{tostring(a.Min)}, {tostring(a.Max)}` end

---------------------------------------------------------------- Ray, Region3, cast parameters
local Ray = typed("Ray")
function Ray.new(origin, direction)
    origin, direction = origin or Vector3.zero, direction or Vector3.zero
    v3arg(origin, "Ray.new") v3arg(direction, "Ray.new")
    return table.freeze(setmetatable({ Origin = origin, Direction = direction }, Ray))
end
function Ray.__index(r, k)
    if k == "Unit" then return Ray.new(r.Origin, r.Direction.Unit) end
    local m = rawget(Ray, k)
    if m ~= nil then return m end
    error(`{tostring(k)} is not a valid member of Ray`, 2)
end
function Ray.ClosestPoint(r, p) v3arg(p, "Ray:ClosestPoint") return r.Origin + r.Direction * math.max(0, (p - r.Origin):Dot(r.Direction)) end
function Ray.Distance(r, p) return (r:ClosestPoint(p) - p).Magnitude end
function Ray.__eq(a, b) return a.Origin == b.Origin and a.Direction == b.Direction end
function Ray.__tostring(r) return `\{{tostring(r.Origin)}}, \{{tostring(r.Direction)}}` end

local Region3 = typed("Region3")
function Region3.new(min, max)
    min, max = min or Vector3.zero, max or Vector3.zero
    v3arg(min, "Region3.new") v3arg(max, "Region3.new")
    local c = (min + max) / 2
    return table.freeze(setmetatable({ CFrame = cf(c.X, c.Y, c.Z, IDENTITY), Size = (max - min):Abs() }, Region3))
end
function Region3.ExpandToGrid(r, res)
    num(res, "Region3:ExpandToGrid")
    local half = r.Size / 2
    local min, max = r.CFrame.Position - half, r.CFrame.Position + half
    return Region3.new(v3(floor(min.X / res) * res, floor(min.Y / res) * res, floor(min.Z / res) * res), v3(ceil(max.X / res) * res, ceil(max.Y / res) * res, ceil(max.Z / res) * res))
end
function Region3.__tostring(r) return `{tostring(r.CFrame)}; {tostring(r.Size)}` end

-- Objects with settable fields. `fields` maps a name to the type it must have.
local function record(name, fields, defaults)
    local T = { __type = name }
    function T.__index(o, k)
        local m = rawget(T, k)
        if m ~= nil then return m end
        if fields[k] then return rawget(o, "_v")[k] end
        error(`{tostring(k)} is not a valid member of {name}`, 2)
    end
    function T.__newindex(o, k, v)
        local kind = fields[k]
        if not kind then error(`{tostring(k)} is not a valid member of {name}`, 2) end
        if kind == "Enum" then
            v = E.toEnum(rawget(o, "_v")[k].EnumType, v)
            if not v then error(`{name}.{k}: wrong EnumItem`, 2) end
        elseif typeOf(v) ~= kind then
            error(`{name}.{k}: {kind} expected, got {typeOf(v)}`, 2)
        end
        rawget(o, "_v")[k] = v
    end
    function T.__tostring(o)
        local parts = {}
        for k in fields do parts[#parts + 1] = k .. "=" .. tostring(rawget(o, "_v")[k]) end
        table.sort(parts)
        return `{name}\{{table.concat(parts, ", ")}}`
    end
    function T.new()
        local v = {}
        for k, d in defaults() do v[k] = d end
        return setmetatable({ _v = v }, T)
    end
    return T
end
local RaycastParams = record("RaycastParams", { FilterDescendantsInstances = "table", FilterType = "Enum", IgnoreWater = "boolean", CollisionGroup = "string", RespectCanCollide = "boolean", BruteForceAllSlow = "boolean" }, function()
    return { FilterDescendantsInstances = {}, FilterType = Enum.RaycastFilterType.Exclude, IgnoreWater = false, CollisionGroup = "Default", RespectCanCollide = false, BruteForceAllSlow = false }
end)
local OverlapParams = record("OverlapParams", { FilterDescendantsInstances = "table", FilterType = "Enum", MaxParts = "number", CollisionGroup = "string", RespectCanCollide = "boolean", BruteForceAllSlow = "boolean" }, function()
    return { FilterDescendantsInstances = {}, FilterType = Enum.RaycastFilterType.Exclude, MaxParts = 0, CollisionGroup = "Default", RespectCanCollide = false, BruteForceAllSlow = false }
end)
for _, T in { RaycastParams, OverlapParams } do
    function T:AddToFilter(what)
        local list = table.clone(self.FilterDescendantsInstances)
        if typeOf(what) == "Instance" then
            list[#list + 1] = what
        elseif type(what) == "table" then
            for _, inst in what do list[#list + 1] = inst end
        else
            error("AddToFilter: Instance or array of Instances expected", 2)
        end
        self.FilterDescendantsInstances = list
    end
end
-- Only raycasts make these.
local RaycastResult = typed("RaycastResult")
function RaycastResult:__tostring() return `RaycastResult\{Instance={self.Instance:GetFullName()}, Position={tostring(self.Position)}, Normal={tostring(self.Normal)}, Material={self.Material.Name}, Distance={fmt(self.Distance)}}` end
function E.raycastResult(inst, position, normal, distance)
    return table.freeze(setmetatable({ Instance = inst, Position = position, Normal = normal, Distance = distance, Material = inst.Material }, RaycastResult))
end

---------------------------------------------------------------- tween, sequences, physics
local TweenInfo = typed("TweenInfo")
function TweenInfo.new(time, style, direction, repeatCount, reverses, delayTime)
    style = if style == nil then Enum.EasingStyle.Quad else E.toEnum(Enum.EasingStyle, style)
    direction = if direction == nil then Enum.EasingDirection.Out else E.toEnum(Enum.EasingDirection, direction)
    if not style then error("TweenInfo.new: EasingStyle expected", 2) end
    if not direction then error("TweenInfo.new: EasingDirection expected", 2) end
    return table.freeze(setmetatable({ Time = num(time, "TweenInfo.new", 1), EasingStyle = style, EasingDirection = direction, RepeatCount = num(repeatCount, "TweenInfo.new", 0), Reverses = reverses == true, DelayTime = num(delayTime, "TweenInfo.new", 0) }, TweenInfo))
end
function TweenInfo:__tostring() return `Time:{fmt(self.Time)} DelayTime:{fmt(self.DelayTime)} RepeatCount:{fmt(self.RepeatCount)} Reverses:{tostring(self.Reverses)} EasingDirection:{self.EasingDirection.Name} EasingStyle:{self.EasingStyle.Name}` end

local NumberRange = typed("NumberRange")
function NumberRange.new(min, max)
    num(min, "NumberRange.new")
    max = num(max, "NumberRange.new", min)
    if max < min then error("NumberRange.new: max must not be less than min", 2) end
    return table.freeze(setmetatable({ Min = min, Max = max }, NumberRange))
end
function NumberRange.__eq(a, b) return a.Min == b.Min and a.Max == b.Max end
function NumberRange:__tostring() return `{fmt(self.Min)} {fmt(self.Max)}` end

local NumberSequenceKeypoint = typed("NumberSequenceKeypoint")
function NumberSequenceKeypoint.new(time, value, envelope)
    return table.freeze(setmetatable({ Time = num(time, "NumberSequenceKeypoint.new"), Value = num(value, "NumberSequenceKeypoint.new"), Envelope = num(envelope, "NumberSequenceKeypoint.new", 0) }, NumberSequenceKeypoint))
end
function NumberSequenceKeypoint:__tostring() return `{fmt(self.Time)} {fmt(self.Value)} {fmt(self.Envelope)}` end
local ColorSequenceKeypoint = typed("ColorSequenceKeypoint")
function ColorSequenceKeypoint.new(time, color)
    return table.freeze(setmetatable({ Time = num(time, "ColorSequenceKeypoint.new"), Value = want(color, "Color3", "ColorSequenceKeypoint.new") }, ColorSequenceKeypoint))
end
function ColorSequenceKeypoint:__tostring() return `{fmt(self.Time)} {tostring(self.Value)}` end

local function sequence(name, Keypoint, valueKind)
    local T = typed(name)
    function T.new(a, b)
        local keys
        if typeOf(a) == valueKind and b == nil then
            keys = { Keypoint.new(0, a), Keypoint.new(1, a) }
        elseif typeOf(a) == valueKind then
            if typeOf(b) ~= valueKind then error(`{name}.new: {valueKind} expected, got {typeOf(b)}`, 2) end
            keys = { Keypoint.new(0, a), Keypoint.new(1, b) }
        elseif type(a) == "table" then
            keys = table.clone(a)
            if #keys < 2 then error(`{name}.new: at least two keypoints are needed`, 2) end
            for i, k in keys do
                if typeOf(k) ~= name .. "Keypoint" then error(`{name}.new: {name}Keypoint expected at index {i}`, 2) end
                if i > 1 and k.Time < keys[i - 1].Time then error(`{name}.new: keypoints must be in time order`, 2) end
            end
            if keys[1].Time ~= 0 or keys[#keys].Time ~= 1 then error(`{name}.new: the first keypoint must be at 0 and the last at 1`, 2) end
        else
            error(`{name}.new: {valueKind} or array of keypoints expected, got {typeOf(a)}`, 2)
        end
        return table.freeze(setmetatable({ Keypoints = table.freeze(keys) }, T))
    end
    function T.__eq(x, y)
        if #x.Keypoints ~= #y.Keypoints then return false end
        for i, k in x.Keypoints do
            if k.Time ~= y.Keypoints[i].Time or k.Value ~= y.Keypoints[i].Value then return false end
        end
        return true
    end
    function T:__tostring()
        local t = {}
        for i, k in self.Keypoints do t[i] = tostring(k) end
        return table.concat(t, " ")
    end
    return T
end
local NumberSequence = sequence("NumberSequence", NumberSequenceKeypoint, "number")
local ColorSequence = sequence("ColorSequence", ColorSequenceKeypoint, "Color3")

local PhysicalProperties = typed("PhysicalProperties")
-- density, friction, elasticity for the materials whose values scripts rely on most.
local materialPhysics = { Plastic = { 0.7, 0.3, 0.5 }, SmoothPlastic = { 0.7, 0.2, 0.5 }, Wood = { 0.35, 0.48, 0.2 }, Metal = { 7.85, 0.4, 0.25 }, Ice = { 0.919, 0.02, 0.15 }, Concrete = { 2.403, 0.7, 0.2 }, Grass = { 0.9, 0.4, 0.1 }, Brick = { 1.922, 0.8, 0.15 }, Sand = { 1.602, 0.5, 0.05 }, Glass = { 2.403, 0.25, 0.2 }, Neon = { 0.7, 0.3, 0.2 } }
function PhysicalProperties.new(a, friction, elasticity, frictionWeight, elasticityWeight)
    if typeOf(a) == "EnumItem" then
        local p = materialPhysics[a.Name] or materialPhysics.Plastic
        a, friction, elasticity = p[1], p[2], p[3]
    end
    return table.freeze(setmetatable({ Density = clamp(num(a, "PhysicalProperties.new"), 0.01, 100), Friction = clamp(num(friction, "PhysicalProperties.new", 0.3), 0, 2), Elasticity = clamp(num(elasticity, "PhysicalProperties.new", 0.5), 0, 1), FrictionWeight = num(frictionWeight, "PhysicalProperties.new", 1), ElasticityWeight = num(elasticityWeight, "PhysicalProperties.new", 1) }, PhysicalProperties))
end
function PhysicalProperties.__eq(a, b) return a.Density == b.Density and a.Friction == b.Friction and a.Elasticity == b.Elasticity end
function PhysicalProperties:__tostring() return `{fmt(self.Density)}, {fmt(self.Friction)}, {fmt(self.Elasticity)}, {fmt(self.FrictionWeight)}, {fmt(self.ElasticityWeight)}` end
E.materialPhysics = materialPhysics

---------------------------------------------------------------- Random
-- A seeded generator (xorshift32). Sequences are repeatable for a seed but are not the same
-- numbers Roblox produces for that seed.
local Random = typed("Random")
local seedCounter = 0
local function nextBits(self)
    local s = self._s
    s = bit32.bxor(s, bit32.lshift(s, 13))
    s = bit32.bxor(s, bit32.rshift(s, 17))
    s = bit32.bxor(s, bit32.lshift(s, 5))
    self._s = s
    return s
end
function Random.new(seed)
    if seed == nil then
        seedCounter += 1
        seed = floor(E.pl.unix() * 1000) + seedCounter * 7919
    end
    local s = bit32.band(floor(num(seed, "Random.new")) * 2654435761, 0xFFFFFFFF)
    local r = setmetatable({ _s = if s == 0 then 0x9E3779B9 else s }, Random)
    nextBits(r)
    return r
end
function Random:NextNumber(min, max)
    local f = nextBits(self) / 4294967296
    if min == nil then return f end
    return num(min, "NextNumber") + (num(max, "NextNumber") - min) * f
end
function Random:NextInteger(min, max)
    num(min, "NextInteger") num(max, "NextInteger")
    if max < min then error("NextInteger: max must not be less than min", 2) end
    return min + floor(nextBits(self) / 4294967296 * (max - min + 1))
end
function Random:NextUnitVector()
    local z = self:NextNumber(-1, 1)
    local a = self:NextNumber(0, 2 * math.pi)
    local r = sqrt(1 - z * z)
    return v3(r * cos(a), r * sin(a), z)
end
function Random:Shuffle(t)
    if type(t) ~= "table" then error("Shuffle: table expected", 2) end
    for i = #t, 2, -1 do
        local j = self:NextInteger(1, i)
        t[i], t[j] = t[j], t[i]
    end
end
function Random:Clone() return setmetatable({ _s = self._s }, Random) end
function Random:__tostring() return "Random" end

---------------------------------------------------------------- DateTime
local DateTime = typed("DateTime")
local function dt(ms) return table.freeze(setmetatable({ UnixTimestampMillis = ms, UnixTimestamp = floor(ms / 1000) }, DateTime)) end
local function fields(t, ms)
    return { Year = t.year, Month = t.month, Day = t.day, Hour = t.hour, Minute = t.min, Second = t.sec, Millisecond = ms % 1000 }
end
local function fromParts(utc, what, y, mo, d, h, mi, s, ms)
    num(y, what)
    local t = os.time({ year = y, month = num(mo, what, 1), day = num(d, what, 1), hour = num(h, what, 0), min = num(mi, what, 0), sec = num(s, what, 0) })
    if not utc then
        -- os.time reads the table as UTC in Luau; shift by the local offset.
        local now = os.time()
        local l, u = os.date("*t", now), os.date("!*t", now)
        t -= os.time(l) - os.time(u)
    end
    return dt(t * 1000 + num(ms, what, 0))
end
function DateTime.now() return dt(floor(E.pl.unix() * 1000)) end
function DateTime.fromUnixTimestamp(s) return dt(floor(num(s, "DateTime.fromUnixTimestamp") * 1000)) end
function DateTime.fromUnixTimestampMillis(ms) return dt(floor(num(ms, "DateTime.fromUnixTimestampMillis"))) end
function DateTime.fromUniversalTime(...) return fromParts(true, "DateTime.fromUniversalTime", ...) end
function DateTime.fromLocalTime(...) return fromParts(false, "DateTime.fromLocalTime", ...) end
function DateTime.fromIsoDate(iso)
    if type(iso) ~= "string" then error("DateTime.fromIsoDate: string expected", 2) end
    local y, mo, d, rest = string.match(iso, "^(%d%d%d%d)-(%d%d)-(%d%d)(.*)$")
    if not y then return nil end
    local h, mi, s, frac, zone = 0, 0, 0, "", "Z"
    if rest ~= "" then
        local hh, mm, ss, f, z = string.match(rest, "^[Tt ](%d%d):(%d%d):?(%d*)%.?(%d*)(.*)$")
        if not hh then return nil end
        h, mi, s, frac, zone = tonumber(hh), tonumber(mm), tonumber(ss) or 0, f, z
    end
    local offset = 0
    local sign, oh, om = string.match(zone, "^([+-])(%d%d):?(%d%d)$")
    if sign then
        offset = (tonumber(oh) * 60 + tonumber(om)) * 60 * (if sign == "-" then -1 else 1)
    elseif zone ~= "" and zone ~= "Z" and zone ~= "z" then
        return nil
    end
    local ms = if frac ~= "" then floor(tonumber("0." .. frac) * 1000 + 0.5) else 0
    return dt((os.time({ year = tonumber(y), month = tonumber(mo), day = tonumber(d), hour = h, min = mi, sec = s }) - offset) * 1000 + ms)
end
function DateTime:ToUniversalTime() return fields(os.date("!*t", self.UnixTimestamp), self.UnixTimestampMillis) end
function DateTime:ToLocalTime() return fields(os.date("*t", self.UnixTimestamp), self.UnixTimestampMillis) end
function DateTime:ToIsoDate() return os.date("!%Y-%m-%dT%H:%M:%SZ", self.UnixTimestamp) end
local months = { "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December" }
local days = { "Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday" }
local function format(self, pattern, utc)
    if type(pattern) ~= "string" then error("DateTime format: string expected", 3) end
    local t = os.date(if utc then "!*t" else "*t", self.UnixTimestamp)
    local ms = self.UnixTimestampMillis % 1000
    local h12 = if t.hour % 12 == 0 then 12 else t.hour % 12
    local tokens = {
        YYYY = string.format("%04d", t.year), YY = string.format("%02d", t.year % 100), MMMM = months[t.month], MMM = string.sub(months[t.month], 1, 3), MM = string.format("%02d", t.month), M = tostring(t.month),
        DD = string.format("%02d", t.day), D = tostring(t.day), dddd = days[t.wday], ddd = string.sub(days[t.wday], 1, 3), HH = string.format("%02d", t.hour), H = tostring(t.hour),
        hh = string.format("%02d", h12), h = tostring(h12), mm = string.format("%02d", t.min), m = tostring(t.min), ss = string.format("%02d", t.sec), s = tostring(t.sec),
        SSS = string.format("%03d", ms), A = if t.hour < 12 then "AM" else "PM", a = if t.hour < 12 then "am" else "pm",
    }
    local out, i = {}, 1
    while i <= #pattern do
        local c = string.sub(pattern, i, i)
        if c == "[" then
            local close = string.find(pattern, "]", i, true) or #pattern
            out[#out + 1] = string.sub(pattern, i + 1, close - 1)
            i = close + 1
        else
            local j = i
            while string.sub(pattern, j + 1, j + 1) == c do j += 1 end
            local run = string.sub(pattern, i, j)
            if string.match(c, "%a") and tokens[run] == nil then error(`DateTime format: "{run}" is not a token Padloom emulates`, 3) end
            out[#out + 1] = tokens[run] or run
            i = j + 1
        end
    end
    return table.concat(out)
end
function DateTime:FormatUniversalTime(pattern) return format(self, pattern, true) end
function DateTime:FormatLocalTime(pattern) return format(self, pattern, false) end
function DateTime.__eq(a, b) return a.UnixTimestampMillis == b.UnixTimestampMillis end
function DateTime.__lt(a, b) return a.UnixTimestampMillis < b.UnixTimestampMillis end
function DateTime.__le(a, b) return a.UnixTimestampMillis <= b.UnixTimestampMillis end
function DateTime:__tostring() return self:ToIsoDate() end

---------------------------------------------------------------- Font, Axes, Faces, PathWaypoint
local Font = typed("Font")
local function font(family, weight, style, what)
    if type(family) ~= "string" then error(`{what}: string expected for the family`, 3) end
    weight = if weight == nil then Enum.FontWeight.Regular else E.toEnum(Enum.FontWeight, weight)
    style = if style == nil then Enum.FontStyle.Normal else E.toEnum(Enum.FontStyle, style)
    if not weight then error(`{what}: FontWeight expected`, 3) end
    if not style then error(`{what}: FontStyle expected`, 3) end
    return table.freeze(setmetatable({ Family = family, Weight = weight, Style = style, Bold = weight.Value >= 600 }, Font))
end
function Font.new(family, weight, style) return font(family, weight, style, "Font.new") end
function Font.fromName(name, weight, style)
    if type(name) ~= "string" then error("Font.fromName: string expected", 2) end
    return font(`rbxasset://fonts/families/{name}.json`, weight, style, "Font.fromName")
end
function Font.fromId(id, weight, style) return font(`rbxassetid://{num(id, "Font.fromId")}`, weight, style, "Font.fromId") end
function Font.fromEnum(item)
    if typeOf(item) ~= "EnumItem" or item.EnumType ~= Enum.Font then error("Font.fromEnum: Enum.Font expected", 2) end
    local name = item.Name
    local weight = if string.find(name, "Bold") then Enum.FontWeight.Bold elseif string.find(name, "Black") then Enum.FontWeight.Heavy elseif string.find(name, "Semibold") then Enum.FontWeight.SemiBold elseif string.find(name, "Medium") then Enum.FontWeight.Medium elseif string.find(name, "Light") then Enum.FontWeight.Light else Enum.FontWeight.Regular
    local style = if string.find(name, "Italic") then Enum.FontStyle.Italic else Enum.FontStyle.Normal
    local family = string.gsub(string.gsub(string.gsub(string.gsub(string.gsub(string.gsub(name, "Semibold", ""), "Bold", ""), "Black", ""), "Medium", ""), "Light", ""), "Italic", "")
    return font(`rbxasset://fonts/families/{family}.json`, weight, style, "Font.fromEnum")
end
function Font.__eq(a, b) return a.Family == b.Family and a.Weight == b.Weight and a.Style == b.Style end
function Font:__tostring() return `Font \{ Family = {self.Family}, Weight = {self.Weight.Name}, Style = {self.Style.Name} }` end

local Axes = typed("Axes")
function Axes.new(...)
    local a = { X = false, Y = false, Z = false }
    for _, item in { ... } do
        if typeOf(item) ~= "EnumItem" then error("Axes.new: Enum.Axis or Enum.NormalId expected", 2) end
        local n = item.Name
        if n == "X" or n == "Left" or n == "Right" then a.X = true elseif n == "Y" or n == "Top" or n == "Bottom" then a.Y = true elseif n == "Z" or n == "Front" or n == "Back" then a.Z = true else error("Axes.new: Enum.Axis or Enum.NormalId expected", 2) end
    end
    a.Left, a.Right, a.Top, a.Bottom, a.Front, a.Back = a.X, a.X, a.Y, a.Y, a.Z, a.Z
    return table.freeze(setmetatable(a, Axes))
end
function Axes:__tostring()
    local t = {}
    for _, k in { "X", "Y", "Z" } do
        if self[k] then t[#t + 1] = k end
    end
    return table.concat(t, ", ")
end
local Faces = typed("Faces")
local faceNames = { "Right", "Top", "Back", "Left", "Bottom", "Front" }
function Faces.new(...)
    local f = { Right = false, Top = false, Back = false, Left = false, Bottom = false, Front = false }
    for _, item in { ... } do
        if typeOf(item) ~= "EnumItem" or item.EnumType ~= Enum.NormalId then error("Faces.new: Enum.NormalId expected", 2) end
        f[item.Name] = true
    end
    return table.freeze(setmetatable(f, Faces))
end
function Faces:__tostring()
    local t = {}
    for _, k in faceNames do
        if self[k] then t[#t + 1] = k end
    end
    return table.concat(t, ", ")
end

local PathWaypoint = typed("PathWaypoint")
function PathWaypoint.new(position, action, label)
    action = if action == nil then Enum.PathWaypointAction.Walk else E.toEnum(Enum.PathWaypointAction, action)
    if not action then error("PathWaypoint.new: PathWaypointAction expected", 2) end
    return table.freeze(setmetatable({ Position = v3arg(position or Vector3.zero, "PathWaypoint.new"), Action = action, Label = if label == nil then "" else tostring(label) }, PathWaypoint))
end
function PathWaypoint:__tostring() return `\{{tostring(self.Position)}}, {self.Action.Name}` end

local types = {
    Vector2 = Vector2, Vector3 = Vector3, Vector2int16 = Vector2int16, Vector3int16 = Vector3int16, CFrame = CFrame, Color3 = Color3, BrickColor = BrickColor,
    UDim = UDim, UDim2 = UDim2, Rect = Rect, Region3 = Region3, Ray = Ray, RaycastParams = RaycastParams, OverlapParams = OverlapParams, TweenInfo = TweenInfo,
    NumberRange = NumberRange, NumberSequence = NumberSequence, NumberSequenceKeypoint = NumberSequenceKeypoint, ColorSequence = ColorSequence, ColorSequenceKeypoint = ColorSequenceKeypoint,
    PhysicalProperties = PhysicalProperties, Random = Random, DateTime = DateTime, Font = Font, Axes = Axes, Faces = Faces, PathWaypoint = PathWaypoint,
}
E.types = types
for name, T in types do
    G[name] = T
    E[name] = T
    table.freeze(T)
end
