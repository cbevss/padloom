-- Padloom emulation, part 4: the game, its services, remotes and require().
-- The emulated game is one local play session: a server side and one client side share the
-- same tree. Which side a call comes from is the side of the script that made it.
local E = ...
local pl, typeOf, Signal, fire, G, Enum, class, classes, data, D, emit = E.pl, E.typeof, E.Signal, E.fire, E.globals, E.Enum, E.class, E.classes, E.data, E.D, E.emit
local Vector3, Vector2, CFrame, Color3, BrickColor, UDim2, Rect = E.Vector3, E.Vector2, E.CFrame, E.Color3, E.BrickColor, E.UDim2, E.Rect
local task = E.task

local function side() return if E.current then E.current.side else "command" end
E.side = side
local function clientOnly(what)
    if side() == "server" then error(`{what} can only be called from the client`, 3) end
end
local function serverOnly(what)
    if side() == "client" then error(`{what} can only be called from the server`, 3) end
end
E.clientOnly, E.serverOnly = clientOnly, serverOnly
local function arg(v, kind, what)
    if typeOf(v) ~= kind then error(`{what}: {kind} expected, got {typeOf(v)}`, 3) end
    return v
end
local function instArg(v, className, what)
    if not E.isA(v, className) then error(`{what}: {className} expected, got {if typeOf(v) == "Instance" then v.ClassName else typeOf(v)}`, 3) end
    return v
end
-- Run `fn` later without tying it to the script that asked (so it survives that script).
function E.after(seconds, fn)
    E.start(nil, function()
        task.wait(seconds)
        fn()
    end)
end
-- Async calls take a moment in Roblox; here they take one frame.
local function async() task.wait() end

---------------------------------------------------------------- game
local services = {}
E.services = services
local function service(name, spec)
    spec = spec or {}
    spec.service = true
    return class(name, "Instance", spec)
end
function E.service(name)
    local inst = services[name]
    if inst then return inst end
    local spec = classes[name]
    if not (spec and spec.service) or name == "DataModel" then return nil end
    inst = E.create(name)
    services[name] = inst
    E.setParent(inst, data[inst], E.game, true)
    return inst
end

local DataModel = service("DataModel", {
    props = { PlaceId = 0, GameId = 0, JobId = "", PlaceVersion = 0, CreatorId = 0, CreatorType = Enum.CreatorType.User, PrivateServerId = "", PrivateServerOwnerId = 0 },
    events = { "Loaded", "Close" },
})
local closers = {}
local function getService(self, name)
    D(self, "GetService")
    if type(name) ~= "string" then error(`GetService: string expected, got {typeOf(name)}`, 2) end
    local inst = E.service(name)
    if not inst then error(`'{name}' is not a valid Service name{if classes[name] then "" else " (Padloom does not emulate a service with this name)"}`, 2) end
    return inst
end
DataModel.methods.GetService = getService
DataModel.methods.FindService = function(self, name) D(self, "FindService") return services[name] end
DataModel.methods.IsLoaded = function(self) D(self, "IsLoaded") return true end
DataModel.methods.BindToClose = function(self, fn)
    D(self, "BindToClose")
    serverOnly("BindToClose")
    if type(fn) ~= "function" then error("BindToClose: function expected", 2) end
    closers[#closers + 1] = { fn = fn, ctx = E.current }
end
DataModel.getters.Workspace = function() return E.service("Workspace") end
-- Stop was pressed: run BindToClose callbacks and give them up to two seconds.
function E.close()
    if E.game then emit(E.game, "Close") end
    for _, c in closers do E.start(c.ctx, c.fn) end
    local deadline = pl.now() + 2
    while E.pendingTasks() > 0 and pl.now() < deadline do
        E.step()
        if pl.test then break end
    end
    if E.flushStore then E.flushStore(true) end
end

---------------------------------------------------------------- containers
service("ReplicatedStorage")
service("ServerStorage")
service("ServerScriptService")
service("StarterPack")
service("ReplicatedFirst")
do
    local removed = false
    classes.ReplicatedFirst.methods.RemoveDefaultLoadingScreen = function(self) D(self, "RemoveDefaultLoadingScreen") removed = true end
    classes.ReplicatedFirst.methods.IsDefaultLoadingGuiRemoved = function(self) D(self, "IsDefaultLoadingGuiRemoved") return removed end
end
service("StarterPlayer", { props = { CameraMaxZoomDistance = 128, CameraMinZoomDistance = 0.5, CharacterWalkSpeed = 16, CharacterJumpPower = 50, CharacterJumpHeight = 7.2, CharacterUseJumpPower = true, CharacterMaxSlopeAngle = 89, HealthDisplayDistance = 100, NameDisplayDistance = 100, AutoJumpEnabled = true, LoadCharacterAppearance = true } })
class("StarterPlayerScripts", "Instance", { creatable = false })
class("StarterCharacterScripts", "StarterPlayerScripts", { creatable = false })
class("PlayerScripts", "Instance", { creatable = false })
class("PlayerGui", "Instance", { creatable = false })
class("Backpack", "Instance", { creatable = false, cloneable = true })
class("StarterGear", "Instance", { creatable = false })

---------------------------------------------------------------- Players, Teams
local Players = service("Players", { props = { RespawnTime = 5, CharacterAutoLoads = true, MaxPlayers = 1, PreferredPlayers = 1 }, events = { "PlayerAdded", "PlayerRemoving" } })
Players.getters.LocalPlayer = function() return if side() == "server" then nil else E.player end
local function playerList()
    local list = {}
    for _, c in data[services.Players].children do
        if data[c].flat.name == "Player" then list[#list + 1] = c end
    end
    return list
end
Players.methods.GetPlayers = function(self) D(self, "GetPlayers") return playerList() end
Players.methods.GetPlayerByUserId = function(self, id)
    D(self, "GetPlayerByUserId")
    for _, p in playerList() do
        if data[p].props.UserId == id then return p end
    end
    return nil
end
Players.methods.GetPlayerFromCharacter = function(self, character)
    D(self, "GetPlayerFromCharacter")
    if character == nil then return nil end
    for _, p in playerList() do
        if data[p].props.Character == character then return p end
    end
    return nil
end

local Player = class("Player", "Instance", {
    creatable = false,
    props = { DisplayName = "Player1", UserId = 1, AccountAge = 0, MembershipType = Enum.MembershipType.None, Neutral = true, TeamColor = BrickColor.new("White"), CameraMaxZoomDistance = 128, CameraMinZoomDistance = 0.5, CameraMode = Enum.CameraMode.Classic, LocaleId = "en-us", HasVerifiedBadge = false },
    refs = { Character = "Model", Team = "Team", RespawnLocation = "SpawnLocation" },
    events = { "CharacterAdded", "CharacterRemoving", "CharacterAppearanceLoaded", "Chatted", "OnTeleport" },
})
Player.hooks.Team = function(inst, d, team, old)
    if old then emit(old, "PlayerRemoved", inst) end
    d.props.Neutral = team == nil
    if team then
        d.props.TeamColor = data[team].props.TeamColor
        emit(team, "PlayerAdded", inst)
    end
end
Player.methods.GetMouse = function(self)
    D(self, "GetMouse")
    clientOnly("GetMouse")
    return E.mouse
end
Player.methods.LoadCharacter = function(self)
    D(self, "LoadCharacter")
    serverOnly("LoadCharacter")
    E.loadCharacter(self)
end
Player.methods.Kick = function(self, message)
    D(self, "Kick")
    pl.log("warn", `{data[self].props.Name} was kicked from the emulated game{if message then ": " .. tostring(message) else ""}`)
    E.removePlayer(self)
end
Player.methods.DistanceFromCharacter = function(self, point)
    local d = D(self, "DistanceFromCharacter")
    arg(point, "Vector3", "DistanceFromCharacter")
    local character = d.props.Character
    local head = character and character:FindFirstChild("Head")
    return if head then (head.Position - point).Magnitude else 0
end
-- The emulated player is in no groups and has no friends list.
Player.methods.IsInGroup = function(self) D(self, "IsInGroup") return false end
Player.methods.GetRankInGroup = function(self) D(self, "GetRankInGroup") return 0 end
Player.methods.GetRoleInGroup = function(self) D(self, "GetRoleInGroup") return "Guest" end
Player.methods.IsFriendsWith = function(self) D(self, "IsFriendsWith") return false end

local Teams = service("Teams")
Teams.methods.GetTeams = function(self)
    local out = {}
    for _, c in D(self, "GetTeams").children do
        if data[c].flat.name == "Team" then out[#out + 1] = c end
    end
    return out
end
local Team = class("Team", "Instance", { props = { TeamColor = BrickColor.new("White"), AutoAssignable = true }, events = { "PlayerAdded", "PlayerRemoved" } })
Team.methods.GetPlayers = function(self)
    D(self, "GetPlayers")
    local out = {}
    for _, p in playerList() do
        if data[p].props.Team == self then out[#out + 1] = p end
    end
    return out
end

---------------------------------------------------------------- RunService
local Run = service("RunService", { events = { "RenderStepped", "PreRender", "PreAnimation", "PreSimulation", "Stepped", "PostSimulation", "Heartbeat" } })
E.renderSteps = {} -- { name, priority, fn, ctx }
Run.methods.IsServer = function(self) D(self, "IsServer") return side() ~= "client" end
Run.methods.IsClient = function(self) D(self, "IsClient") return side() ~= "server" end
-- The emulation is a local play test, which is what Studio is.
Run.methods.IsStudio = function(self) D(self, "IsStudio") return true end
Run.methods.IsRunning = function(self) D(self, "IsRunning") return true end
Run.methods.IsRunMode = function(self) D(self, "IsRunMode") return false end
Run.methods.IsEdit = function(self) D(self, "IsEdit") return false end
Run.methods.BindToRenderStep = function(self, name, priority, fn)
    D(self, "BindToRenderStep")
    clientOnly("BindToRenderStep")
    if type(name) ~= "string" then error("BindToRenderStep: string expected for the name", 2) end
    if type(priority) ~= "number" then error("BindToRenderStep: number expected for the priority", 2) end
    if type(fn) ~= "function" then error("BindToRenderStep: function expected", 2) end
    table.insert(E.renderSteps, { name = name, priority = priority, fn = fn, ctx = E.current })
    table.sort(E.renderSteps, function(a, b) return a.priority < b.priority end)
end
Run.methods.UnbindFromRenderStep = function(self, name)
    D(self, "UnbindFromRenderStep")
    for i = #E.renderSteps, 1, -1 do
        if E.renderSteps[i].name == name then table.remove(E.renderSteps, i) end
    end
end

---------------------------------------------------------------- TweenService
local easeIn = {
    Linear = function(t) return t end,
    Sine = function(t) return 1 - math.cos(t * math.pi / 2) end,
    Quad = function(t) return t * t end,
    Cubic = function(t) return t ^ 3 end,
    Quart = function(t) return t ^ 4 end,
    Quint = function(t) return t ^ 5 end,
    Exponential = function(t) return if t == 0 then 0 else 2 ^ (10 * t - 10) end,
    Circular = function(t) return 1 - math.sqrt(1 - t * t) end,
    Back = function(t) return 2.70158 * t ^ 3 - 1.70158 * t * t end,
    Elastic = function(t)
        if t == 0 or t == 1 then return t end
        return -(2 ^ (10 * t - 10)) * math.sin((t * 10 - 10.75) * (2 * math.pi) / 3)
    end,
}
local function bounceOut(t)
    local n, d = 7.5625, 2.75
    if t < 1 / d then return n * t * t end
    if t < 2 / d then t -= 1.5 / d return n * t * t + 0.75 end
    if t < 2.5 / d then t -= 2.25 / d return n * t * t + 0.9375 end
    t -= 2.625 / d
    return n * t * t + 0.984375
end
easeIn.Bounce = function(t) return 1 - bounceOut(1 - t) end
local function ease(alpha, style, direction)
    local f = easeIn[style.Name]
    alpha = math.clamp(alpha, 0, 1)
    if direction.Name == "In" then return f(alpha) end
    if direction.Name == "Out" then return 1 - f(1 - alpha) end
    if alpha < 0.5 then return f(alpha * 2) / 2 end
    return 1 - f((1 - alpha) * 2) / 2
end
local function lerp(a, b, t)
    local kind = typeOf(a)
    if kind == "number" then return a + (b - a) * t end
    if kind == "boolean" then return if t >= 1 then b else a end
    if kind == "Vector3" or kind == "Vector2" or kind == "CFrame" or kind == "Color3" or kind == "UDim2" then return a:Lerp(b, t) end
    if kind == "UDim" then return E.UDim.new(a.Scale + (b.Scale - a.Scale) * t, a.Offset + (b.Offset - a.Offset) * t) end
    if kind == "Rect" then return Rect.new(a.Min:Lerp(b.Min, t), a.Max:Lerp(b.Max, t)) end
    return nil
end
local tweenable = { number = true, boolean = true, Vector3 = true, Vector2 = true, CFrame = true, Color3 = true, UDim2 = true, UDim = true, Rect = true }
local tweens = {} -- playing tweens
local Tween = class("Tween", "Instance", { creatable = false, props = { PlaybackState = Enum.PlaybackState.Begin }, optional = { TweenInfo = "TweenInfo" }, refs = { Instance = "Instance" }, events = { "Completed" } })
local function finishTween(tween, d, state)
    local i = table.find(tweens, tween)
    if i then table.remove(tweens, i) end
    E.set(tween, "PlaybackState", state)
    emit(tween, "Completed", state)
end
Tween.methods.Play = function(self)
    local d = D(self, "Play")
    if d.props.PlaybackState == Enum.PlaybackState.Playing or d.props.PlaybackState == Enum.PlaybackState.Delayed then return end
    local target = d.props.Instance
    if d.props.PlaybackState ~= Enum.PlaybackState.Paused then
        d.elapsed = 0
        d.from = {}
        for k in d.goals do d.from[k] = target[k] end
    end
    -- A newer tween takes over any property an older one was driving.
    for _, other in table.clone(tweens) do
        local od = data[other]
        if other ~= self and od.props.Instance == target then
            for k in d.goals do
                if od.goals[k] ~= nil then
                    finishTween(other, od, Enum.PlaybackState.Cancelled)
                    break
                end
            end
        end
    end
    if not table.find(tweens, self) then table.insert(tweens, self) end
    E.set(self, "PlaybackState", if d.elapsed < d.props.TweenInfo.DelayTime then Enum.PlaybackState.Delayed else Enum.PlaybackState.Playing)
end
Tween.methods.Pause = function(self)
    local d = D(self, "Pause")
    local i = table.find(tweens, self)
    if not i then return end
    table.remove(tweens, i)
    E.set(self, "PlaybackState", Enum.PlaybackState.Paused)
end
Tween.methods.Cancel = function(self)
    local d = D(self, "Cancel")
    local i = table.find(tweens, self)
    if i then table.remove(tweens, i) end
    d.elapsed = 0
    E.set(self, "PlaybackState", Enum.PlaybackState.Cancelled)
    if i then emit(self, "Completed", Enum.PlaybackState.Cancelled) end
end
function E.updateTweens(dt)
    for _, tween in table.clone(tweens) do
        local d = data[tween]
        local info, target = d.props.TweenInfo, d.props.Instance
        if data[target].destroyed then
            finishTween(tween, d, Enum.PlaybackState.Cancelled)
            continue
        end
        d.elapsed += dt
        local t = d.elapsed - info.DelayTime
        if t < 0 then continue end
        if d.props.PlaybackState == Enum.PlaybackState.Delayed then E.set(tween, "PlaybackState", Enum.PlaybackState.Playing) end
        local leg = math.max(info.Time, 1e-6)
        local cycle = if info.Reverses then leg * 2 else leg
        local cycles = if info.RepeatCount < 0 then math.huge else info.RepeatCount + 1
        local done = t >= cycle * cycles
        local alpha
        if done then
            alpha = if info.Reverses then 0 else 1
        else
            local into = t % cycle
            alpha = if into <= leg then into / leg else 1 - (into - leg) / leg
        end
        local eased = ease(alpha, info.EasingStyle, info.EasingDirection)
        for k, goal in d.goals do target[k] = if alpha >= 1 then goal else lerp(d.from[k], goal, eased) end
        if done then finishTween(tween, d, Enum.PlaybackState.Completed) end
    end
end
local TweenService = service("TweenService")
TweenService.methods.Create = function(self, target, info, goals)
    D(self, "Create")
    arg(target, "Instance", "TweenService:Create")
    arg(info, "TweenInfo", "TweenService:Create")
    if type(goals) ~= "table" then error("TweenService:Create: table of property goals expected", 2) end
    local kept = {}
    for k, goal in goals do
        local kind = data[target].flat.kind[k]
        if kind ~= "prop" and kind ~= "getter" then error(`TweenService:Create no property named '{tostring(k)}' for object '{data[target].props.Name}'`, 2) end
        local now = target[k]
        if not tweenable[typeOf(now)] then error(`TweenService:Create property named '{k}' cannot be tweened due to type mismatch (property is a '{typeOf(now)}', but given type is '{typeOf(goal)}')`, 2) end
        if typeOf(now) ~= typeOf(goal) then error(`TweenService:Create property named '{k}' cannot be tweened due to type mismatch (property is a '{typeOf(now)}', but given type is '{typeOf(goal)}')`, 2) end
        kept[k] = goal
    end
    local tween = E.create("Tween")
    local d = data[tween]
    d.props.TweenInfo, d.props.Instance, d.goals, d.elapsed = info, target, kept, 0
    return tween
end
TweenService.methods.GetValue = function(self, alpha, style, direction)
    D(self, "GetValue")
    arg(alpha, "number", "GetValue")
    style, direction = E.toEnum(Enum.EasingStyle, style), E.toEnum(Enum.EasingDirection, direction)
    if not style or not direction then error("GetValue: EasingStyle and EasingDirection expected", 2) end
    return ease(alpha, style, direction)
end

---------------------------------------------------------------- Lighting, SoundService, Debris
local Lighting = service("Lighting", {
    props = { ClockTime = 14, Brightness = 3, GeographicLatitude = 0, Ambient = Color3.fromRGB(70, 70, 70), OutdoorAmbient = Color3.fromRGB(70, 70, 70), FogColor = Color3.fromRGB(192, 192, 192), FogStart = 0, FogEnd = 100000, GlobalShadows = true, ExposureCompensation = 0, EnvironmentDiffuseScale = 1, EnvironmentSpecularScale = 1, ColorShift_Top = Color3.new(), ColorShift_Bottom = Color3.new() },
    events = { "LightingChanged" },
})
Lighting.hooks.ClockTime = function(inst, d, v)
    d.props.ClockTime = v % 24
    emit(inst, "LightingChanged", true)
    local s = d.propSignals.TimeOfDay
    if s then fire(s) end
end
Lighting.getters.TimeOfDay = function(_, d)
    local t = d.props.ClockTime
    local h = math.floor(t)
    local m = math.floor((t - h) * 60)
    local s = math.floor(((t - h) * 60 - m) * 60 + 0.5)
    if s == 60 then m, s = m + 1, 0 end
    return string.format("%02d:%02d:%02d", h, m, s)
end
Lighting.setters.TimeOfDay = function(inst, _, v)
    local h, m, s = string.match(tostring(v), "^(%d+):?(%d*):?(%d*)$")
    if not h then error(`Unable to assign property TimeOfDay. "{tostring(v)}" is not a time of day`, 3) end
    inst.ClockTime = tonumber(h) + (tonumber(m) or 0) / 60 + (tonumber(s) or 0) / 3600
end
Lighting.methods.GetMinutesAfterMidnight = function(self) return D(self, "GetMinutesAfterMidnight").props.ClockTime * 60 end
Lighting.methods.SetMinutesAfterMidnight = function(self, minutes)
    D(self, "SetMinutesAfterMidnight")
    self.ClockTime = arg(minutes, "number", "SetMinutesAfterMidnight") / 60
end
Lighting.methods.GetSunDirection = function(self)
    local d = D(self, "GetSunDirection")
    local a = (d.props.ClockTime - 6) / 24 * 2 * math.pi
    local lat = math.rad(d.props.GeographicLatitude)
    return Vector3.new(math.cos(a) * math.cos(lat), math.sin(a), -math.cos(a) * math.sin(lat)).Unit
end

local SoundService = service("SoundService", { props = { RespectFilteringEnabled = false, DistanceFactor = 3.33, DopplerScale = 1, RolloffScale = 1 } })
-- Padloom plays no audio: a Sound keeps its playing state and position, and that is all.
local Sound = class("Sound", "Instance", {
    props = { SoundId = "", Volume = 0.5, PlaybackSpeed = 1, Looped = false, TimePosition = 0, RollOffMaxDistance = 10000, RollOffMinDistance = 10, PlayOnRemove = false },
    events = { "Played", "Paused", "Resumed", "Stopped", "Ended", "DidLoop" },
})
E.playingSounds = {}
Sound.getters.IsPlaying = function(_, d) return d.playing == true end
Sound.getters.Playing = Sound.getters.IsPlaying
Sound.getters.IsPaused = function(_, d) return d.playing ~= true end
Sound.getters.TimeLength = function() return 0 end
Sound.getters.IsLoaded = function() return true end
Sound.methods.Play = function(self)
    local d = D(self, "Play")
    d.props.TimePosition = 0
    d.playing = true
    E.playingSounds[self] = true
    emit(self, "Played", d.props.SoundId)
end
Sound.methods.Pause = function(self)
    local d = D(self, "Pause")
    if not d.playing then return end
    d.playing = false
    E.playingSounds[self] = nil
    emit(self, "Paused", d.props.SoundId)
end
Sound.methods.Resume = function(self)
    local d = D(self, "Resume")
    if d.playing then return end
    d.playing = true
    E.playingSounds[self] = true
    emit(self, "Resumed", d.props.SoundId)
end
Sound.methods.Stop = function(self)
    local d = D(self, "Stop")
    local was = d.playing
    d.playing = false
    d.props.TimePosition = 0
    E.playingSounds[self] = nil
    if was then emit(self, "Stopped", d.props.SoundId) end
end
Sound.setters.Playing = function(inst, d, v)
    if type(v) ~= "boolean" then error(`Unable to assign property Playing. boolean expected, got {typeOf(v)}`, 3) end
    if v and not d.playing then inst:Resume() elseif not v and d.playing then inst:Pause() end
end
SoundService.methods.PlayLocalSound = function(self, sound)
    D(self, "PlayLocalSound")
    instArg(sound, "Sound", "PlayLocalSound"):Play()
end

local Debris = service("Debris")
Debris.methods.AddItem = function(self, item, lifetime)
    D(self, "AddItem")
    arg(item, "Instance", "Debris:AddItem")
    E.after(if lifetime == nil then 10 else arg(lifetime, "number", "Debris:AddItem"), function() E.destroy(item) end)
end

---------------------------------------------------------------- HttpService
local Http = service("HttpService", { props = { HttpEnabled = false } })
Http.methods.JSONEncode = function(self, value)
    D(self, "JSONEncode")
    local ok, text = pcall(pl.json_encode, value)
    if not ok then error("JSONEncode: " .. string.gsub(tostring(text), "^runtime error: ", ""), 2) end
    return text
end
Http.methods.JSONDecode = function(self, text)
    D(self, "JSONDecode")
    if type(text) ~= "string" then error(`JSONDecode: string expected, got {typeOf(text)}`, 2) end
    local value, err = pl.json_decode(text)
    if err then error("Can't parse JSON", 2) end
    return value
end
local guid = E.Random.new()
Http.methods.GenerateGUID = function(self, wrap)
    D(self, "GenerateGUID")
    local function hex(n)
        local out = {}
        for i = 1, n do out[i] = string.format("%X", guid:NextInteger(0, 15)) end
        return table.concat(out)
    end
    local id = `{hex(8)}-{hex(4)}-4{hex(3)}-{string.format("%X", guid:NextInteger(8, 11))}{hex(3)}-{hex(12)}`
    return if wrap == false then id else "{" .. id .. "}"
end
Http.methods.UrlEncode = function(self, text)
    D(self, "UrlEncode")
    if type(text) ~= "string" then error(`UrlEncode: string expected, got {typeOf(text)}`, 2) end
    return (string.gsub(text, "[^%w%-_%.~]", function(c) return string.format("%%%02X", string.byte(c)) end))
end
for _, name in { "GetAsync", "PostAsync", "RequestAsync" } do
    Http.methods[name] = function(self)
        D(self, name)
        error("Http requests are not enabled. The emulated game has no network access", 2)
    end
end

---------------------------------------------------------------- DataStoreService
-- Stores are kept in a file in Padloom's data folder, so they survive between runs.
local store, storeDirty, storeSaved = nil, false, 0
local function loadStore()
    if store then return store end
    local text = pl.store_read()
    local decoded = if text ~= "" then pl.json_decode(text) else nil
    store = if type(decoded) == "table" then decoded else {}
    return store
end
function E.flushStore(force)
    if not storeDirty or (not force and pl.now() - storeSaved < 1) then return end
    storeDirty, storeSaved = false, pl.now()
    local ok, err = pcall(pl.store_write, pl.json_encode(store))
    if not ok then pl.log("error", "DataStoreService: " .. tostring(err)) end
end
local function storable(value, what, depth)
    local kind = typeOf(value)
    if kind == "table" then
        if depth > 60 then error(`{what}: tables cannot be cyclic`, 0) end
        for k, v in value do
            if type(k) ~= "string" and type(k) ~= "number" then error(`{what}: {typeOf(k)} keys cannot be stored`, 0) end
            storable(v, what, depth + 1)
        end
    elseif kind ~= "string" and kind ~= "number" and kind ~= "boolean" then
        error(`{what}: a {kind} cannot be stored`, 0)
    end
end
local function plain(value, what)
    if value == nil then error(`{what}: the value cannot be nil`, 3) end
    local fine, problem = pcall(storable, value, what, 0)
    if not fine then error(problem, 3) end
    local ok, text = pcall(pl.json_encode, value)
    if not ok then error(`{what}: the value cannot be stored ({string.gsub(tostring(text), "^runtime error: ", "")})`, 3) end
    if #text > 4194304 then error(`{what}: the value is over the 4 MB limit`, 3) end
    return (pl.json_decode(text))
end
local function keyArg(key, what)
    if type(key) == "number" then key = tostring(key) end
    if type(key) ~= "string" or key == "" then error(`{what}: the key must be a non-empty string`, 3) end
    if #key > 50 then error(`{what}: the key is over the 50 character limit`, 3) end
    return key
end
local function copy(v)
    if type(v) ~= "table" then return v end
    local out = {}
    for k, x in v do out[k] = copy(x) end
    return out
end
local GlobalDataStore = class("GlobalDataStore", "Instance", { creatable = false })
local function bucket(d) -- the table of keys for this store
    local all = loadStore()
    all[d.storeKey] = all[d.storeKey] or {}
    return all[d.storeKey]
end
local function writeKey(d, key, value)
    bucket(d)[key] = value
    storeDirty = true
end
local function checkOrdered(d, value, what)
    if d.ordered and (type(value) ~= "number" or value % 1 ~= 0) then error(`{what}: an OrderedDataStore only holds whole numbers`, 3) end
end
GlobalDataStore.methods.GetAsync = function(self, key)
    local d = D(self, "GetAsync")
    key = keyArg(key, "GetAsync")
    async()
    return copy(bucket(d)[key])
end
GlobalDataStore.methods.SetAsync = function(self, key, value)
    local d = D(self, "SetAsync")
    key = keyArg(key, "SetAsync")
    value = plain(value, "SetAsync")
    checkOrdered(d, value, "SetAsync")
    async()
    writeKey(d, key, value)
end
GlobalDataStore.methods.UpdateAsync = function(self, key, transform)
    local d = D(self, "UpdateAsync")
    key = keyArg(key, "UpdateAsync")
    if type(transform) ~= "function" then error("UpdateAsync: function expected", 2) end
    async()
    local new = transform(copy(bucket(d)[key]))
    if new == nil then return copy(bucket(d)[key]) end
    new = plain(new, "UpdateAsync")
    checkOrdered(d, new, "UpdateAsync")
    writeKey(d, key, new)
    return copy(new)
end
GlobalDataStore.methods.IncrementAsync = function(self, key, delta)
    local d = D(self, "IncrementAsync")
    key = keyArg(key, "IncrementAsync")
    delta = if delta == nil then 1 else arg(delta, "number", "IncrementAsync")
    async()
    local now = bucket(d)[key]
    if now ~= nil and type(now) ~= "number" then error("IncrementAsync: the stored value is not a number", 2) end
    writeKey(d, key, (now or 0) + delta)
    return bucket(d)[key]
end
GlobalDataStore.methods.RemoveAsync = function(self, key)
    local d = D(self, "RemoveAsync")
    key = keyArg(key, "RemoveAsync")
    async()
    local old = bucket(d)[key]
    writeKey(d, key, nil)
    return copy(old)
end
class("DataStore", "GlobalDataStore", { creatable = false })
local Ordered = class("OrderedDataStore", "GlobalDataStore", { creatable = false })
local Pages = E.typed("DataStorePages")
function Pages:GetCurrentPage() return table.clone(self._pages[self._index] or {}) end
function Pages:AdvanceToNextPageAsync()
    if self._index >= #self._pages then error("No pages to advance to", 2) end
    async()
    self._index += 1
    self.IsFinished = self._index >= #self._pages
end
Ordered.methods.GetSortedAsync = function(self, ascending, pageSize, min, max)
    local d = D(self, "GetSortedAsync")
    if type(ascending) ~= "boolean" then error("GetSortedAsync: boolean expected for ascending", 2) end
    arg(pageSize, "number", "GetSortedAsync")
    if pageSize < 1 or pageSize > 100 then error("GetSortedAsync: the page size must be between 1 and 100", 2) end
    async()
    local entries = {}
    for key, value in bucket(d) do
        if (min == nil or value >= min) and (max == nil or value <= max) then entries[#entries + 1] = { key = key, value = value } end
    end
    table.sort(entries, function(a, b)
        if a.value == b.value then return a.key < b.key end
        if ascending then return a.value < b.value end
        return a.value > b.value
    end)
    local pages = {}
    for i, entry in entries do
        local page = math.ceil(i / pageSize)
        pages[page] = pages[page] or {}
        table.insert(pages[page], entry)
    end
    return setmetatable({ _pages = pages, _index = 1, IsFinished = #pages <= 1 }, Pages)
end
local DataStoreService = service("DataStoreService")
local opened = {}
local function open(className, key, ordered)
    if not opened[key] then
        local inst = E.create(className, { Name = key })
        data[inst].storeKey, data[inst].ordered = key, ordered
        opened[key] = inst
    end
    return opened[key]
end
local function storeName(name, scope, what)
    if type(name) ~= "string" or name == "" then error(`{what}: the name must be a non-empty string`, 3) end
    if #name > 50 then error(`{what}: the name is over the 50 character limit`, 3) end
    if scope ~= nil and (type(scope) ~= "string" or scope == "" or #scope > 50) then error(`{what}: the scope must be a string of 1 to 50 characters`, 3) end
    return name .. "/" .. (scope or "global")
end
DataStoreService.methods.GetDataStore = function(self, name, scope)
    D(self, "GetDataStore")
    serverOnly("GetDataStore")
    return open("DataStore", "data/" .. storeName(name, scope, "GetDataStore"), false)
end
DataStoreService.methods.GetGlobalDataStore = function(self)
    D(self, "GetGlobalDataStore")
    serverOnly("GetGlobalDataStore")
    return open("GlobalDataStore", "global", false)
end
DataStoreService.methods.GetOrderedDataStore = function(self, name, scope)
    D(self, "GetOrderedDataStore")
    serverOnly("GetOrderedDataStore")
    return open("OrderedDataStore", "ordered/" .. storeName(name, scope, "GetOrderedDataStore"), true)
end

---------------------------------------------------------------- MemoryStoreService
-- Lives for the session only, with the expiry times Roblox applies.
local MemoryStoreService = service("MemoryStoreService")
local function expiry(seconds, what)
    arg(seconds, "number", what)
    if seconds <= 0 or seconds > 3888000 then error(`{what}: the expiration must be between 1 second and 45 days`, 3) end
    return pl.now() + seconds
end
local function alive(entry) return entry ~= nil and entry.expires > pl.now() end
local SortedMap = E.typed("MemoryStoreSortedMap")
function SortedMap:GetAsync(key)
    key = keyArg(key, "GetAsync")
    async()
    local e = self._items[key]
    if alive(e) then return copy(e.value), e.sortKey end
    return nil
end
function SortedMap:SetAsync(key, value, expiration, sortKey)
    key = keyArg(key, "SetAsync")
    value = plain(value, "SetAsync")
    local expires = expiry(expiration, "SetAsync")
    async()
    self._items[key] = { value = value, expires = expires, sortKey = sortKey }
    return true
end
function SortedMap:UpdateAsync(key, transform, expiration)
    key = keyArg(key, "UpdateAsync")
    if type(transform) ~= "function" then error("UpdateAsync: function expected", 2) end
    local expires = expiry(expiration, "UpdateAsync")
    async()
    local e = self._items[key]
    local new, sortKey = transform(if alive(e) then copy(e.value) else nil, if alive(e) then e.sortKey else nil)
    if new == nil then return nil end
    self._items[key] = { value = plain(new, "UpdateAsync"), expires = expires, sortKey = sortKey }
    return copy(new), sortKey
end
function SortedMap:RemoveAsync(key)
    key = keyArg(key, "RemoveAsync")
    async()
    self._items[key] = nil
end
function SortedMap:GetRangeAsync(direction, count, lower, upper)
    direction = E.toEnum(Enum.SortDirection, direction)
    if not direction then error("GetRangeAsync: Enum.SortDirection expected", 2) end
    arg(count, "number", "GetRangeAsync")
    if count < 1 or count > 200 then error("GetRangeAsync: the count must be between 1 and 200", 2) end
    async()
    local out = {}
    for key, e in self._items do
        local bound = if type(lower) == "table" then lower.key else lower
        local top = if type(upper) == "table" then upper.key else upper
        if alive(e) and (bound == nil or key > bound) and (top == nil or key < top) then out[#out + 1] = { key = key, value = copy(e.value), sortKey = e.sortKey } end
    end
    table.sort(out, function(a, b)
        if direction.Name == "Ascending" then return a.key < b.key end
        return a.key > b.key
    end)
    for i = #out, count + 1, -1 do out[i] = nil end
    return out
end
local HashMap = E.typed("MemoryStoreHashMap")
HashMap.GetAsync = function(self, key)
    key = keyArg(key, "GetAsync")
    async()
    local e = self._items[key]
    return if alive(e) then copy(e.value) else nil
end
HashMap.SetAsync, HashMap.RemoveAsync = SortedMap.SetAsync, SortedMap.RemoveAsync
HashMap.UpdateAsync = function(self, key, transform, expiration)
    return (SortedMap.UpdateAsync(self, key, transform, expiration))
end
local Queue = E.typed("MemoryStoreQueue")
function Queue:AddAsync(value, expiration, priority)
    value = plain(value, "AddAsync")
    local expires = expiry(expiration, "AddAsync")
    async()
    self._serial += 1
    table.insert(self._items, { value = value, expires = expires, priority = priority or 0, serial = self._serial, hiddenUntil = 0 })
    table.sort(self._items, function(a, b)
        if a.priority == b.priority then return a.serial < b.serial end
        return a.priority > b.priority
    end)
end
function Queue:ReadAsync(count, allOrNothing, waitTimeout)
    arg(count, "number", "ReadAsync")
    if count < 1 or count > 100 then error("ReadAsync: the count must be between 1 and 100", 2) end
    local deadline = pl.now() + (if waitTimeout == nil or waitTimeout < 0 then 0 else waitTimeout)
    while true do
        async()
        local now = pl.now()
        local got = {}
        for _, item in self._items do
            if item.expires > now and item.hiddenUntil <= now then
                got[#got + 1] = item
                if #got == count then break end
            end
        end
        if #got > 0 and not (allOrNothing and #got < count) then
            self._reads += 1
            local id = "read-" .. self._reads
            local values = {}
            for i, item in got do
                item.hiddenUntil = now + self._invisibility
                item.read = id
                values[i] = copy(item.value)
            end
            return values, id
        end
        if now >= deadline then return {}, nil end
    end
end
function Queue:RemoveAsync(id)
    if type(id) ~= "string" then error("RemoveAsync: the id returned by ReadAsync is expected", 2) end
    async()
    for i = #self._items, 1, -1 do
        if self._items[i].read == id then table.remove(self._items, i) end
    end
end
local memory = {}
local function memoryOpen(kind, name, make)
    if type(name) ~= "string" or name == "" then error("MemoryStoreService: the name must be a non-empty string", 3) end
    local key = kind .. "/" .. name
    if not memory[key] then memory[key] = make() end
    return memory[key]
end
MemoryStoreService.methods.GetSortedMap = function(self, name)
    D(self, "GetSortedMap")
    serverOnly("GetSortedMap")
    return memoryOpen("map", name, function() return setmetatable({ _items = {} }, SortedMap) end)
end
MemoryStoreService.methods.GetHashMap = function(self, name)
    D(self, "GetHashMap")
    serverOnly("GetHashMap")
    return memoryOpen("hash", name, function() return setmetatable({ _items = {} }, HashMap) end)
end
MemoryStoreService.methods.GetQueue = function(self, name, invisibility)
    D(self, "GetQueue")
    serverOnly("GetQueue")
    return memoryOpen("queue", name, function() return setmetatable({ _items = {}, _serial = 0, _reads = 0, _invisibility = invisibility or 30 }, Queue) end)
end

---------------------------------------------------------------- TeleportService, MarketplaceService
-- The emulated game is a single place with no Roblox servers behind it, so teleports fail the
-- way they do in a Studio play test and nothing can be bought.
local Teleport = service("TeleportService", { events = { "TeleportInitFailed", "LocalPlayerArrivedFromTeleport" } })
local teleportSettings = {}
local function teleportFails(player, placeId)
    local message = `Teleport to place {placeId} failed: the emulated game is a single local place`
    pl.log("warn", message)
    task.defer(function()
        emit(services.TeleportService, "TeleportInitFailed", player, Enum.TeleportResult.Failure, message, placeId)
        if player then emit(player, "OnTeleport", Enum.TeleportState.Failed, placeId, "") end
    end)
    return message
end
Teleport.methods.Teleport = function(self, placeId, player)
    D(self, "Teleport")
    arg(placeId, "number", "Teleport")
    if player ~= nil then instArg(player, "Player", "Teleport") elseif side() == "server" then error("Teleport: a Player is needed when called from the server", 2) end
    teleportFails(player or E.player, placeId)
end
Teleport.methods.TeleportToPlaceInstance = function(self, placeId, _, player)
    D(self, "TeleportToPlaceInstance")
    arg(placeId, "number", "TeleportToPlaceInstance")
    teleportFails(player or E.player, placeId)
end
Teleport.methods.TeleportAsync = function(self, placeId, players)
    D(self, "TeleportAsync")
    serverOnly("TeleportAsync")
    arg(placeId, "number", "TeleportAsync")
    if type(players) ~= "table" or #players == 0 then error("TeleportAsync: a list of Players is expected", 2) end
    for _, p in players do instArg(p, "Player", "TeleportAsync") end
    async()
    error(teleportFails(players[1], placeId), 2)
end
Teleport.methods.ReserveServer = function(self)
    D(self, "ReserveServer")
    serverOnly("ReserveServer")
    async()
    error("ReserveServer failed: reserved servers need Roblox's servers, which the emulated game cannot reach", 2)
end
Teleport.methods.GetLocalPlayerTeleportData = function(self) D(self, "GetLocalPlayerTeleportData") clientOnly("GetLocalPlayerTeleportData") return nil end
Teleport.methods.GetArrivingTeleportGui = function(self) D(self, "GetArrivingTeleportGui") return nil end
Teleport.methods.SetTeleportSetting = function(self, name, value) D(self, "SetTeleportSetting") teleportSettings[arg(name, "string", "SetTeleportSetting")] = value end
Teleport.methods.GetTeleportSetting = function(self, name) D(self, "GetTeleportSetting") return teleportSettings[name] end

local Market = service("MarketplaceService", { events = { "PromptPurchaseFinished", "PromptProductPurchaseFinished", "PromptGamePassPurchaseFinished" }, callbacks = { ProcessReceipt = true } })
local function prompt(method, event, userIdFirst)
    Market.methods[method] = function(self, player, id)
        D(self, method)
        instArg(player, "Player", method)
        arg(id, "number", method)
        pl.log("info", `{method}: {data[player].props.Name} was shown a prompt for {id} and it closed without a purchase (nothing can be bought in the emulated game)`)
        task.defer(function() emit(services.MarketplaceService, event, if userIdFirst then data[player].props.UserId else player, id, false) end)
    end
end
prompt("PromptPurchase", "PromptPurchaseFinished", false)
prompt("PromptProductPurchase", "PromptProductPurchaseFinished", true)
prompt("PromptGamePassPurchase", "PromptGamePassPurchaseFinished", false)
Market.methods.UserOwnsGamePassAsync = function(self, userId, id)
    D(self, "UserOwnsGamePassAsync")
    arg(userId, "number", "UserOwnsGamePassAsync") arg(id, "number", "UserOwnsGamePassAsync")
    async()
    return false
end
Market.methods.PlayerOwnsAsset = function(self, player, id)
    D(self, "PlayerOwnsAsset")
    instArg(player, "Player", "PlayerOwnsAsset") arg(id, "number", "PlayerOwnsAsset")
    async()
    return false
end
Market.methods.GetProductInfo = function(self, id)
    D(self, "GetProductInfo")
    arg(id, "number", "GetProductInfo")
    async()
    error("MarketplaceService:GetProductInfo() failed: product details come from Roblox's web services, which the emulated game cannot reach", 2)
end

---------------------------------------------------------------- CollectionService
local Collection = service("CollectionService", { events = { "TagAdded", "TagRemoved" } })
local function tagSignals(tag)
    if type(tag) ~= "string" then error("CollectionService: string expected for the tag", 3) end
    if not E.tagSignals[tag] then E.tagSignals[tag] = { added = Signal.new("InstanceAdded"), removed = Signal.new("InstanceRemoved") } end
    return E.tagSignals[tag]
end
Collection.methods.AddTag = function(self, inst, tag) D(self, "AddTag") arg(inst, "Instance", "AddTag"):AddTag(tag) end
Collection.methods.RemoveTag = function(self, inst, tag) D(self, "RemoveTag") arg(inst, "Instance", "RemoveTag"):RemoveTag(tag) end
Collection.methods.HasTag = function(self, inst, tag) D(self, "HasTag") return arg(inst, "Instance", "HasTag"):HasTag(tag) end
Collection.methods.GetTags = function(self, inst) D(self, "GetTags") return arg(inst, "Instance", "GetTags"):GetTags() end
Collection.methods.GetTagged = function(self, tag)
    D(self, "GetTagged")
    local out = {}
    for inst in E.tagged[tag] or {} do out[#out + 1] = inst end
    table.sort(out, function(a, b) return data[a].id < data[b].id end)
    return out
end
Collection.methods.GetAllTags = function(self)
    D(self, "GetAllTags")
    local out = {}
    for tag, set in E.tagged do
        if next(set) ~= nil then out[#out + 1] = tag end
    end
    table.sort(out)
    return out
end
Collection.methods.GetInstanceAddedSignal = function(self, tag) D(self, "GetInstanceAddedSignal") return tagSignals(tag).added end
Collection.methods.GetInstanceRemovedSignal = function(self, tag) D(self, "GetInstanceRemovedSignal") return tagSignals(tag).removed end

---------------------------------------------------------------- PhysicsService
local Physics = service("PhysicsService")
local groups = { { name = "Default", off = {} } }
local function group(name, what)
    for i, g in groups do
        if g.name == name then return g, i end
    end
    if what then error(`{what}: "{tostring(name)}" is not a registered collision group`, 3) end
    return nil
end
function E.collidable(a, b)
    if a == b and a == "Default" then return true end
    local ga, gb = group(a), group(b)
    if not ga or not gb then return true end
    return not ga.off[b]
end
Physics.methods.RegisterCollisionGroup = function(self, name)
    D(self, "RegisterCollisionGroup")
    serverOnly("RegisterCollisionGroup")
    if type(name) ~= "string" or name == "" then error("RegisterCollisionGroup: non-empty string expected", 2) end
    if group(name) then error(`RegisterCollisionGroup: "{name}" is already registered`, 2) end
    if #groups >= 32 then error("RegisterCollisionGroup: no more than 32 collision groups", 2) end
    table.insert(groups, { name = name, off = {} })
end
Physics.methods.UnregisterCollisionGroup = function(self, name)
    D(self, "UnregisterCollisionGroup")
    if name == "Default" then error("UnregisterCollisionGroup: the Default group cannot be removed", 2) end
    local _, i = group(name, "UnregisterCollisionGroup")
    table.remove(groups, i)
    for _, g in groups do g.off[name] = nil end
end
Physics.methods.IsCollisionGroupRegistered = function(self, name) D(self, "IsCollisionGroupRegistered") return group(name) ~= nil end
Physics.methods.CollisionGroupSetCollidable = function(self, a, b, collidable)
    D(self, "CollisionGroupSetCollidable")
    local ga, gb = group(a, "CollisionGroupSetCollidable"), group(b, "CollisionGroupSetCollidable")
    if type(collidable) ~= "boolean" then error("CollisionGroupSetCollidable: boolean expected", 2) end
    ga.off[b] = if collidable then nil else true
    gb.off[a] = if collidable then nil else true
end
Physics.methods.CollisionGroupsAreCollidable = function(self, a, b)
    D(self, "CollisionGroupsAreCollidable")
    group(a, "CollisionGroupsAreCollidable") group(b, "CollisionGroupsAreCollidable")
    return E.collidable(a, b)
end
Physics.methods.GetRegisteredCollisionGroups = function(self)
    D(self, "GetRegisteredCollisionGroups")
    local out = {}
    for i, g in groups do
        local mask = 0
        for j, other in groups do
            if not g.off[other.name] then mask += 2 ^ (j - 1) end
        end
        out[i] = { name = g.name, mask = mask }
    end
    return out
end
Physics.methods.GetMaxCollisionGroups = function(self) D(self, "GetMaxCollisionGroups") return 32 end

---------------------------------------------------------------- PathfindingService
-- Paths are found on a grid over flat ground (A*), walking round parts that block the way.
-- Climbing and jumping links are not modelled.
local Pathfinding = service("PathfindingService")
local Path = class("Path", "Instance", { creatable = false, props = { Status = Enum.PathStatus.NoPath }, events = { "Blocked", "Unblocked" } })
local function findPath(d, start, goal)
    local radius, height, spacing = d.agent.AgentRadius, d.agent.AgentHeight, d.agent.WaypointSpacing
    local floor = E.raycast(start + Vector3.new(0, 0.5, 0), Vector3.new(0, -50, 0), nil)
    local ground = if floor then floor.Position.Y else start.Y - 3
    local boxes = {}
    for part in E.parts do
        local pd = data[part]
        if pd.props.CanCollide and not E.inCharacter(part) then
            local lo, hi = E.aabb(pd.props.CFrame, pd.props.Size)
            if hi.Y > ground + 0.6 and lo.Y < ground + height then boxes[#boxes + 1] = { lo.X - radius, lo.Z - radius, hi.X + radius, hi.Z + radius } end
        end
    end
    local function blocked(x, z)
        for _, b in boxes do
            if x > b[1] and x < b[3] and z > b[2] and z < b[4] then return true end
        end
        return false
    end
    if blocked(start.X, start.Z) then return nil, Enum.PathStatus.FailStartNotEmpty end
    if blocked(goal.X, goal.Z) then return nil, Enum.PathStatus.FailFinishNotEmpty end
    local cell = spacing
    local gx, gz = math.round((goal.X - start.X) / cell), math.round((goal.Z - start.Z) / cell)
    local function key(x, z) return x * 100003 + z end
    local open, cost, from, closed = { { 0, 0, 0 } }, { [key(0, 0)] = 0 }, {}, {}
    local expanded = 0
    local found
    while #open > 0 and expanded < 6000 do
        local best = 1
        for i = 2, #open do
            if open[i][3] < open[best][3] then best = i end
        end
        local node = table.remove(open, best)
        local x, z = node[1], node[2]
        local k = key(x, z)
        if closed[k] then continue end
        closed[k] = true
        expanded += 1
        if x == gx and z == gz then found = k break end
        for dx = -1, 1 do
            for dz = -1, 1 do
                if dx == 0 and dz == 0 then continue end
                local nx, nz = x + dx, z + dz
                local nk = key(nx, nz)
                if closed[nk] or blocked(start.X + nx * cell, start.Z + nz * cell) then continue end
                -- No cutting corners between two blocked cells.
                if dx ~= 0 and dz ~= 0 and (blocked(start.X + nx * cell, start.Z + z * cell) or blocked(start.X + x * cell, start.Z + nz * cell)) then continue end
                local c = cost[k] + (if dx ~= 0 and dz ~= 0 then 1.4142 else 1)
                if cost[nk] == nil or c < cost[nk] then
                    cost[nk] = c
                    from[nk] = { x, z }
                    table.insert(open, { nx, nz, c + math.sqrt((gx - nx) ^ 2 + (gz - nz) ^ 2) })
                end
            end
        end
    end
    if not found then return nil, Enum.PathStatus.NoPath end
    local cells = { { gx, gz } }
    local at = from[found]
    while at do
        table.insert(cells, 1, at)
        at = from[key(at[1], at[2])]
    end
    local points = {}
    for i, c in cells do
        local y = start.Y + (goal.Y - start.Y) * (if #cells > 1 then (i - 1) / (#cells - 1) else 1)
        points[i] = E.PathWaypoint.new(if i == #cells then goal else Vector3.new(start.X + c[1] * cell, y, start.Z + c[2] * cell))
    end
    return points, Enum.PathStatus.Success
end
Path.methods.ComputeAsync = function(self, start, goal)
    local d = D(self, "ComputeAsync")
    arg(start, "Vector3", "ComputeAsync") arg(goal, "Vector3", "ComputeAsync")
    async()
    local points, status = findPath(d, start, goal)
    d.waypoints = points or {}
    E.set(self, "Status", status)
end
Path.methods.GetWaypoints = function(self) return table.clone(D(self, "GetWaypoints").waypoints or {}) end
Pathfinding.methods.CreatePath = function(self, params)
    D(self, "CreatePath")
    if params ~= nil and type(params) ~= "table" then error("CreatePath: table of agent parameters expected", 2) end
    local agent = { AgentRadius = 2, AgentHeight = 5, WaypointSpacing = 4 }
    for k, v in params or {} do
        if k == "AgentRadius" or k == "AgentHeight" or k == "WaypointSpacing" then
            agent[k] = arg(v, "number", "CreatePath")
        elseif k ~= "AgentCanJump" and k ~= "AgentCanClimb" and k ~= "Costs" then
            error(`CreatePath: "{tostring(k)}" is not an agent parameter`, 2)
        end
    end
    if agent.WaypointSpacing <= 0 or agent.WaypointSpacing == math.huge then agent.WaypointSpacing = 4 end
    local path = E.create("Path")
    data[path].agent = agent
    return path
end
Pathfinding.methods.FindPathAsync = function(self, start, goal)
    D(self, "FindPathAsync")
    local path = self:CreatePath()
    path:ComputeAsync(start, goal)
    return path
end

---------------------------------------------------------------- StarterGui, GuiService
local StarterGui = service("StarterGui", { props = { ShowDevelopmentGui = true, ScreenOrientation = 0 } })
local core, coreGui = {}, {}
local coreNames = { SendNotification = "call", ChatMakeSystemMessage = "call", ResetButtonCallback = "value", TopbarEnabled = "value", ChatActive = "value", BadgesNotificationsActive = "value", PointsNotificationsActive = "value", ChatBarDisabled = "value", DevConsoleVisible = "value" }
StarterGui.methods.SetCore = function(self, name, value)
    D(self, "SetCore")
    if not coreNames[name] then error(`SetCore: {tostring(name)} has not been registered by the CoreScripts (Padloom emulates: SendNotification, ChatMakeSystemMessage, ResetButtonCallback, TopbarEnabled, ChatActive, BadgesNotificationsActive, PointsNotificationsActive, ChatBarDisabled, DevConsoleVisible)`, 2) end
    if name == "SendNotification" then
        if type(value) ~= "table" then error("SetCore SendNotification: table expected", 2) end
        pl.log("info", `[Notification] {tostring(value.Title or "")}{if value.Text then ": " .. tostring(value.Text) else ""}`)
    elseif name == "ChatMakeSystemMessage" then
        if type(value) ~= "table" then error("SetCore ChatMakeSystemMessage: table expected", 2) end
        pl.log("info", `[Chat] {tostring(value.Text or "")}`)
    else
        core[name] = value
    end
end
StarterGui.methods.GetCore = function(self, name)
    D(self, "GetCore")
    if coreNames[name] ~= "value" then error(`GetCore: {tostring(name)} has not been registered by the CoreScripts`, 2) end
    return core[name]
end
StarterGui.methods.SetCoreGuiEnabled = function(self, kind, enabled)
    D(self, "SetCoreGuiEnabled")
    kind = E.toEnum(Enum.CoreGuiType, kind)
    if not kind then error("SetCoreGuiEnabled: Enum.CoreGuiType expected", 2) end
    if type(enabled) ~= "boolean" then error("SetCoreGuiEnabled: boolean expected", 2) end
    if kind.Name == "All" then
        for _, item in Enum.CoreGuiType:GetEnumItems() do coreGui[item.Name] = enabled end
    else
        coreGui[kind.Name] = enabled
    end
end
StarterGui.methods.GetCoreGuiEnabled = function(self, kind)
    D(self, "GetCoreGuiEnabled")
    kind = E.toEnum(Enum.CoreGuiType, kind)
    if not kind then error("GetCoreGuiEnabled: Enum.CoreGuiType expected", 2) end
    return coreGui[kind.Name] ~= false
end

local GuiService = service("GuiService", { props = { AutoSelectGuiEnabled = true, TouchControlsEnabled = true }, refs = { SelectedObject = "GuiObject" }, events = { "MenuOpened", "MenuClosed" } })
E.guiInset = 36
GuiService.getters.MenuIsOpen = function() return false end
GuiService.getters.TopbarInset = function() return Rect.new(0, 0, E.input.viewW, E.guiInset) end
GuiService.methods.GetGuiInset = function(self) D(self, "GetGuiInset") return Vector2.new(0, E.guiInset), Vector2.new(0, 0) end
GuiService.methods.IsTenFootInterface = function(self) D(self, "IsTenFootInterface") return false end

---------------------------------------------------------------- content, localisation, text
local Content = service("ContentProvider", { props = { BaseUrl = "https://www.roblox.com/" } })
Content.getters.RequestQueueSize = function() return 0 end
-- Nothing is downloaded in the emulated game, so there is nothing to wait for: every asset
-- reports as fetched straight away.
Content.methods.PreloadAsync = function(self, list, callback)
    D(self, "PreloadAsync")
    if type(list) ~= "table" then error("PreloadAsync: array of Instances or content ids expected", 2) end
    if callback ~= nil and type(callback) ~= "function" then error("PreloadAsync: function expected for the callback", 2) end
    local ids = {}
    local function collect(inst)
        local d = data[inst]
        for _, k in { "SoundId", "Image", "MeshId", "TextureID", "AnimationId", "Texture" } do
            if d.flat.kind[k] == "prop" and d.props[k] ~= "" then ids[#ids + 1] = d.props[k] end
        end
    end
    for _, item in list do
        if typeOf(item) == "Instance" then
            collect(item)
            for _, c in E.descendants(item) do collect(c) end
        elseif type(item) == "string" then
            ids[#ids + 1] = item
        else
            error("PreloadAsync: array of Instances or content ids expected", 2)
        end
    end
    async()
    if callback then
        for _, id in ids do callback(id, Enum.AssetFetchStatus.Success) end
    end
end

local Localization = service("LocalizationService", { props = { RobloxLocaleId = "en-us", SystemLocaleId = "en-us" } })
local Translator = class("Translator", "Instance", { creatable = false, props = { LocaleId = "en-us" } })
-- No localisation tables exist in the emulated game, so text has no translation and comes back
-- as written, which is what Roblox does for text it has no entry for.
Translator.methods.Translate = function(self, context, text)
    D(self, "Translate")
    arg(context, "Instance", "Translate")
    return arg(text, "string", "Translate")
end
Translator.methods.FormatByKey = function(self, key)
    D(self, "FormatByKey")
    error(`FormatByKey: no translation table has the key "{tostring(key)}"`, 2)
end
local function translator(locale)
    local t = E.create("Translator")
    data[t].props.LocaleId = locale
    return t
end
Localization.methods.GetTranslatorForPlayerAsync = function(self, player)
    D(self, "GetTranslatorForPlayerAsync")
    instArg(player, "Player", "GetTranslatorForPlayerAsync")
    async()
    return translator(data[player].props.LocaleId)
end
Localization.methods.GetTranslatorForLocaleAsync = function(self, locale)
    D(self, "GetTranslatorForLocaleAsync")
    arg(locale, "string", "GetTranslatorForLocaleAsync")
    async()
    return translator(locale)
end

local TextService = service("TextService")
-- Text is measured with an average glyph width (half the font size), not real font metrics.
function E.textSize(text, size, width)
    local glyph = size * 0.5
    local lines, widest = 0, 0
    for line in string.gmatch(text .. "\n", "(.-)\n") do
        local w = utf8.len(line) or #line
        if width and width > 0 and w * glyph > width then
            local per = math.max(1, math.floor(width / glyph))
            lines += math.ceil(w / per)
            widest = math.max(widest, math.min(w, per) * glyph)
        else
            lines += 1
            widest = math.max(widest, w * glyph)
        end
    end
    return Vector2.new(math.ceil(widest), math.ceil(math.max(lines, 1) * size * 1.2))
end
TextService.methods.GetTextSize = function(self, text, size, font, frame)
    D(self, "GetTextSize")
    arg(text, "string", "GetTextSize") arg(size, "number", "GetTextSize") arg(frame, "Vector2", "GetTextSize")
    if not E.toEnum(Enum.Font, font) then error("GetTextSize: Enum.Font expected", 2) end
    return E.textSize(text, size, frame.X)
end
local FilterResult = E.typed("TextFilterResult")
-- As in a Studio play test, text comes back unfiltered.
function FilterResult:GetNonChatStringForBroadcastAsync() async() return self._text end
function FilterResult:GetNonChatStringForUserAsync() async() return self._text end
function FilterResult:GetChatForUserAsync() async() return self._text end
TextService.methods.FilterStringAsync = function(self, text, fromUserId)
    D(self, "FilterStringAsync")
    serverOnly("FilterStringAsync")
    arg(text, "string", "FilterStringAsync") arg(fromUserId, "number", "FilterStringAsync")
    async()
    return setmetatable({ _text = text }, FilterResult)
end

---------------------------------------------------------------- HapticService
local Haptic = service("HapticService")
local motors = { Large = 0, Small = 0 }
local function pad(kind, what)
    kind = E.toEnum(Enum.UserInputType, kind)
    if not kind then error(`{what}: Enum.UserInputType expected`, 3) end
    return kind == Enum.UserInputType.Gamepad1 and (select(8, pl.pad())) == true
end
local function motor(m, what)
    m = E.toEnum(Enum.VibrationMotor, m)
    if not m then error(`{what}: Enum.VibrationMotor expected`, 3) end
    return m
end
Haptic.methods.IsVibrationSupported = function(self, kind) D(self, "IsVibrationSupported") return pad(kind, "IsVibrationSupported") end
Haptic.methods.IsMotorSupported = function(self, kind, m)
    D(self, "IsMotorSupported")
    return pad(kind, "IsMotorSupported") and motors[motor(m, "IsMotorSupported").Name] ~= nil
end
Haptic.methods.SetMotor = function(self, kind, m, value)
    D(self, "SetMotor")
    local on = pad(kind, "SetMotor")
    m = motor(m, "SetMotor")
    arg(value, "number", "SetMotor")
    if motors[m.Name] == nil then return end
    motors[m.Name] = math.clamp(value, 0, 1)
    if on then pl.rumble(motors.Large, motors.Small) end
end
Haptic.methods.GetMotor = function(self, kind, m)
    D(self, "GetMotor")
    pad(kind, "GetMotor")
    return motors[motor(m, "GetMotor").Name] or 0
end

---------------------------------------------------------------- remotes
-- Arguments cross the server/client boundary as copies: tables are copied, functions and
-- metatables do not travel, Instances and data types arrive as themselves.
local function cross(value, seen)
    local kind = typeOf(value)
    if kind == "function" or kind == "thread" then return nil end
    if kind ~= "table" then return value end
    seen = seen or {}
    if seen[value] then error("tables cannot be cyclic", 0) end
    seen[value] = true
    local out = {}
    for k, v in value do
        local tk = type(k)
        if tk == "string" or tk == "number" then out[k] = cross(v, seen) end
    end
    seen[value] = nil
    return out
end
local function crossAll(...)
    local n = select("#", ...)
    local out = table.create(n)
    for i = 1, n do out[i] = cross((select(i, ...))) end
    return out, n
end
-- Deliver to an event; anything fired before the first listener connects waits for it.
local function deliver(inst, event, ...)
    local d = data[inst]
    local sig = inst[event]
    if E.listening(sig) then
        fire(sig, ...)
        return
    end
    d.pending = d.pending or {}
    local queue = d.pending[event] or {}
    d.pending[event] = queue
    if #queue >= 256 then
        pl.log("warn", `Remote event invocation queue exhausted for {E.fullName(inst)}; did you forget to implement {event}?`)
        table.remove(queue, 1)
    end
    table.insert(queue, table.pack(...))
    sig._onConnect = function()
        sig._onConnect = nil
        local waiting = d.pending[event]
        d.pending[event] = nil
        task.defer(function()
            for _, args in waiting or {} do fire(sig, table.unpack(args, 1, args.n)) end
        end)
    end
end
local function remoteEvent(name)
    local R = class(name, "Instance", { events = { "OnServerEvent", "OnClientEvent" } })
    R.methods.FireServer = function(self, ...)
        D(self, "FireServer")
        clientOnly("FireServer")
        local args, n = crossAll(...)
        local player = E.player
        task.defer(function() deliver(self, "OnServerEvent", player, table.unpack(args, 1, n)) end)
    end
    R.methods.FireClient = function(self, player, ...)
        D(self, "FireClient")
        serverOnly("FireClient")
        if not E.isA(player, "Player") then error("FireClient: player argument must be a Player object", 2) end
        local args, n = crossAll(...)
        task.defer(function() deliver(self, "OnClientEvent", table.unpack(args, 1, n)) end)
    end
    R.methods.FireAllClients = function(self, ...)
        D(self, "FireAllClients")
        serverOnly("FireAllClients")
        if #playerList() == 0 then return end
        local args, n = crossAll(...)
        task.defer(function() deliver(self, "OnClientEvent", table.unpack(args, 1, n)) end)
    end
end
remoteEvent("RemoteEvent")
-- Delivery in the emulated game is never lossy or out of order, so this behaves like RemoteEvent.
remoteEvent("UnreliableRemoteEvent")

-- Run `fn` as a task of `ctx` and wait for what it returns (errors come back to the caller).
local function callIn(ctx, fn, ...)
    local args = table.pack(...)
    local result, waiting
    E.start(ctx, function()
        result = table.pack(pcall(fn, table.unpack(args, 1, args.n)))
        if waiting then E.resume(waiting) end
    end)
    if not result then E.yield(function(co) waiting = co end) end
    if not result[1] then error(result[2], 3) end
    return table.unpack(result, 2, result.n)
end
local RemoteFunction = class("RemoteFunction", "Instance", { callbacks = { OnServerInvoke = true, OnClientInvoke = true } })
local function awaitCallback(d, name)
    while not d.callbacks[name] do
        task.wait()
        if d.destroyed then error(`RemoteFunction was destroyed while waiting for {name}`, 3) end
    end
    return d.callbacks[name]
end
RemoteFunction.methods.InvokeServer = function(self, ...)
    local d = D(self, "InvokeServer")
    clientOnly("InvokeServer")
    local args, n = crossAll(...)
    local callback = awaitCallback(d, "OnServerInvoke")
    local results, count = crossAll(callIn(d.callbackCtx, callback, E.player, table.unpack(args, 1, n)))
    return table.unpack(results, 1, count)
end
RemoteFunction.methods.InvokeClient = function(self, player, ...)
    local d = D(self, "InvokeClient")
    serverOnly("InvokeClient")
    if not E.isA(player, "Player") then error("InvokeClient: player argument must be a Player object", 2) end
    local args, n = crossAll(...)
    local callback = awaitCallback(d, "OnClientInvoke")
    local results, count = crossAll(callIn(d.callbackCtx, callback, table.unpack(args, 1, n)))
    return table.unpack(results, 1, count)
end

---------------------------------------------------------------- scripts and require
function E.makeEnv(script)
    return setmetatable({ script = script }, { __index = G, __metatable = "The metatable is locked" })
end
local function compile(inst)
    local d = data[inst]
    local fn, err = pl.compile(d.source or "", "=" .. E.fullName(inst))
    if not fn then return nil, err end
    setfenv(fn, E.makeEnv(inst))
    return fn
end
E.compileScript = compile
function G.require(module)
    if type(module) == "number" then error("require(assetId) is not available: the emulated game cannot download modules", 2) end
    if not E.isA(module, "ModuleScript") then error("Attempted to call require with invalid argument(s).", 2) end
    local d = data[module]
    local me = coroutine.running()
    local state = d.module
    if state then
        if state.loading then
            if state.thread == me or (state.waiting and state.waiting[me]) then error(`Requested module was required recursively ({E.fullName(module)})`, 2) end
            state.waiting = state.waiting or {}
            state.waiting[me] = true
            while state.loading do task.wait() end
        end
        if state.failed then error("Requested module experienced an error while loading", 2) end
        return state.value
    end
    state = { loading = true, thread = me }
    d.module = state
    local fn, err = compile(module)
    if not fn then
        state.loading, state.failed = false, true
        E.reportError(err)
        error("Requested module experienced an error while loading", 2)
    end
    local results = table.pack(pcall(fn))
    state.loading = false
    if not results[1] then
        state.failed = true
        if string.find(tostring(results[2]), E.STOPPED, 1, true) then error(results[2], 0) end
        E.reportError(results[2])
        error("Requested module experienced an error while loading", 2)
    end
    if results.n ~= 2 then
        state.failed = true
        error("Module code did not return exactly one value", 2)
    end
    state.value = results[2]
    return state.value
end
