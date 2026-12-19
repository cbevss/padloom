-- Padloom emulation, part 6: the world. Workspace and its queries, the camera, humanoids and a
-- small physics step, tools, prompts, chat, the player, running scripts, the frame loop and what
-- the Emulation page shows (explorer, properties, preview).
local E = ...
local pl, typeOf, Signal, fire, G, Enum, class, classes, data, D, emit = E.pl, E.typeof, E.Signal, E.fire, E.globals, E.Enum, E.class, E.classes, E.data, E.D, E.emit
local Vector3, Vector2, CFrame, Color3, BrickColor = E.Vector3, E.Vector2, E.CFrame, E.Color3, E.BrickColor
local task, input, services = E.task, E.input, E.services
local abs, min, max, floor, huge = math.abs, math.min, math.max, math.floor, math.huge
local State = Enum.HumanoidStateType

---------------------------------------------------------------- boxes and rays
-- The axis-aligned box around a part: low corner, high corner.
function E.aabb(cf, size)
    local m = cf._m
    local hx, hy, hz = size.X / 2, size.Y / 2, size.Z / 2
    local ex = abs(m[1]) * hx + abs(m[2]) * hy + abs(m[3]) * hz
    local ey = abs(m[4]) * hx + abs(m[5]) * hy + abs(m[6]) * hz
    local ez = abs(m[7]) * hx + abs(m[8]) * hy + abs(m[9]) * hz
    return Vector3.new(cf.X - ex, cf.Y - ey, cf.Z - ez), Vector3.new(cf.X + ex, cf.Y + ey, cf.Z + ez)
end
-- Same box as six numbers, kept on the part until it moves or is resized.
local function box(d)
    local p = d.props
    if d.boxCF ~= p.CFrame or d.boxSize ~= p.Size then
        local lo, hi = E.aabb(p.CFrame, p.Size)
        d.boxCF, d.boxSize, d.box = p.CFrame, p.Size, { lo.X, lo.Y, lo.Z, hi.X, hi.Y, hi.Z }
    end
    return d.box
end

local parts = {} -- every BasePart under Workspace
E.parts = parts
local stir = 0   -- goes up whenever something that others could rest on changes
local function inWorkspace(inst)
    local a = inst
    local ws = services.Workspace
    while a do
        if a == ws then return true end
        a = data[a].parent
    end
    return false
end
function E.inCharacter(part) return data[part].rigOf ~= nil end

local function untouch(inst, d)
    if not d.touching then return end
    for other in d.touching do
        local od = data[other]
        if od.touching then od.touching[inst] = nil end
        if not od.destroyed then emit(other, "TouchEnded", inst) end
    end
    d.touching = nil
end
table.insert(E.treeHooks, function(inst, d)
    if not d.flat.isa.BasePart then return end
    local inside = not d.destroyed and inWorkspace(inst)
    if inside and not parts[inst] then
        parts[inst] = true
        d.moved = true
        stir += 1
    elseif not inside and parts[inst] then
        parts[inst] = nil
        stir += 1
        untouch(inst, d)
    end
end)
table.insert(E.destroyHooks, function(inst, d)
    if parts[inst] then
        parts[inst] = nil
        stir += 1
    end
    untouch(inst, d)
end)

-- Does a RaycastParams / OverlapParams filter let this part through?
local function filterOf(params)
    if params == nil then return nil end
    local set = {}
    for _, inst in params.FilterDescendantsInstances do
        if typeOf(inst) == "Instance" then set[inst] = true end
    end
    return { set = set, include = params.FilterType.Name == "Include" or params.FilterType.Name == "Whitelist", collide = params.RespectCanCollide, group = params.CollisionGroup }
end
local function passes(part, d, f)
    if not d.props.CanQuery then return false end
    if not f then return true end
    if f.collide and not d.props.CanCollide then return false end
    if not E.collidable(f.group, d.props.CollisionGroup) then return false end
    local listed = false
    local a = part
    while a do
        if f.set[a] then listed = true break end
        a = data[a].parent
    end
    return listed == f.include
end

-- The nearest part a ray hits, as a RaycastResult. Parts are tested as the boxes they are.
function E.raycast(origin, direction, params)
    local f = filterOf(params)
    local best, bestPart, bestAxis, bestSign = 1, nil, 0, 0
    local ox, oy, oz, dx, dy, dz = origin.X, origin.Y, origin.Z, direction.X, direction.Y, direction.Z
    for part in parts do
        local d = data[part]
        if passes(part, d, f) then
            local p = d.props
            local m, s = p.CFrame._m, p.Size
            local rx, ry, rz = ox - p.CFrame.X, oy - p.CFrame.Y, oz - p.CFrame.Z
            local o = { m[1] * rx + m[4] * ry + m[7] * rz, m[2] * rx + m[5] * ry + m[8] * rz, m[3] * rx + m[6] * ry + m[9] * rz }
            local v = { m[1] * dx + m[4] * dy + m[7] * dz, m[2] * dx + m[5] * dy + m[8] * dz, m[3] * dx + m[6] * dy + m[9] * dz }
            local h = { s.X / 2, s.Y / 2, s.Z / 2 }
            local tmin, tmax, axis, sign = -huge, huge, 0, 0
            local hit = true
            for i = 1, 3 do
                if abs(v[i]) < 1e-12 then
                    if abs(o[i]) > h[i] then hit = false break end
                else
                    local t1, t2 = (-h[i] - o[i]) / v[i], (h[i] - o[i]) / v[i]
                    local sg = -1
                    if t1 > t2 then t1, t2, sg = t2, t1, 1 end
                    if t1 > tmin then tmin, axis, sign = t1, i, sg end
                    if t2 < tmax then tmax = t2 end
                    if tmin > tmax then hit = false break end
                end
            end
            -- A ray that starts inside a part does not hit it.
            if hit and tmin >= 0 and tmin < best then best, bestPart, bestAxis, bestSign = tmin, part, axis, sign end
        end
    end
    if not bestPart then return nil end
    local m = data[bestPart].props.CFrame._m
    local normal = Vector3.new(m[bestAxis] * bestSign, m[bestAxis + 3] * bestSign, m[bestAxis + 6] * bestSign)
    return E.raycastResult(bestPart, origin + direction * best, normal, direction.Magnitude * best)
end

local function overlapping(lo, hi, params, skip, test)
    local f = filterOf(params)
    local limit = if params and params.MaxParts > 0 then params.MaxParts else huge
    local out = {}
    for part in parts do
        local d = data[part]
        if part ~= skip and passes(part, d, f) then
            local b = box(d)
            if b[1] <= hi.X and b[4] >= lo.X and b[2] <= hi.Y and b[5] >= lo.Y and b[3] <= hi.Z and b[6] >= lo.Z and (not test or test(b)) then
                out[#out + 1] = part
                if #out >= limit then break end
            end
        end
    end
    table.sort(out, function(a, b) return data[a].id < data[b].id end)
    return out
end
local function paramsArg(params, kind, what)
    if params ~= nil and typeOf(params) ~= kind then error(`{what}: {kind} expected, got {typeOf(params)}`, 3) end
    return params
end
local function v3arg(v, what)
    if typeOf(v) ~= "Vector3" then error(`{what}: Vector3 expected, got {typeOf(v)}`, 3) end
    return v
end

---------------------------------------------------------------- Workspace, Camera
local Workspace = class("Workspace", "Model", { service = true, props = { Gravity = 196.2, FallenPartsDestroyHeight = -500, StreamingEnabled = false }, refs = { CurrentCamera = "Camera" } })
Workspace.getters.DistributedGameTime = function() return pl.now() end
Workspace.methods.Raycast = function(self, origin, direction, params)
    D(self, "Raycast")
    v3arg(origin, "Raycast") v3arg(direction, "Raycast")
    return E.raycast(origin, direction, paramsArg(params, "RaycastParams", "Raycast"))
end
-- The three overlap queries compare bounding boxes, including for rotated parts.
Workspace.methods.GetPartBoundsInBox = function(self, cf, size, params)
    D(self, "GetPartBoundsInBox")
    if typeOf(cf) ~= "CFrame" then error(`GetPartBoundsInBox: CFrame expected, got {typeOf(cf)}`, 2) end
    local lo, hi = E.aabb(cf, v3arg(size, "GetPartBoundsInBox"))
    return overlapping(lo, hi, paramsArg(params, "OverlapParams", "GetPartBoundsInBox"))
end
Workspace.methods.GetPartBoundsInRadius = function(self, position, radius, params)
    D(self, "GetPartBoundsInRadius")
    v3arg(position, "GetPartBoundsInRadius")
    if type(radius) ~= "number" then error("GetPartBoundsInRadius: number expected for the radius", 2) end
    local r = Vector3.new(radius, radius, radius)
    return overlapping(position - r, position + r, paramsArg(params, "OverlapParams", "GetPartBoundsInRadius"), nil, function(b)
        local x, y, z = math.clamp(position.X, b[1], b[4]), math.clamp(position.Y, b[2], b[5]), math.clamp(position.Z, b[3], b[6])
        return (x - position.X) ^ 2 + (y - position.Y) ^ 2 + (z - position.Z) ^ 2 <= radius * radius
    end)
end
Workspace.methods.GetPartsInPart = function(self, part, params)
    D(self, "GetPartsInPart")
    if not E.isA(part, "BasePart") then error("GetPartsInPart: BasePart expected", 2) end
    local lo, hi = E.aabb(data[part].props.CFrame, data[part].props.Size)
    return overlapping(lo, hi, paramsArg(params, "OverlapParams", "GetPartsInPart"), part)
end
Workspace.methods.GetServerTimeNow = function(self) D(self, "GetServerTimeNow") return pl.unix() end

local Camera = class("Camera", "Instance", {
    props = { CFrame = CFrame.new(0, 10, 20), Focus = CFrame.identity, FieldOfView = 70, CameraType = Enum.CameraType.Custom, HeadLocked = true },
    refs = { CameraSubject = "Instance" },
})
Camera.getters.ViewportSize = function() return Vector2.new(input.viewW, input.viewH) end
Camera.getters.NearPlaneZ = function() return -0.1 end
local function focal(d) return (input.viewH / 2) / math.tan(math.rad(d.props.FieldOfView) / 2) end
local function project(d, point)
    local p = d.props.CFrame:PointToObjectSpace(point)
    local depth = -p.Z
    local f = focal(d)
    local scale = if abs(depth) < 1e-6 then 0 else f / depth
    local x, y = input.viewW / 2 + p.X * scale, input.viewH / 2 - p.Y * scale
    return x, y, depth
end
Camera.methods.WorldToViewportPoint = function(self, point)
    local d = D(self, "WorldToViewportPoint")
    local x, y, depth = project(d, v3arg(point, "WorldToViewportPoint"))
    return Vector3.new(x, y, depth), depth > 0 and x >= 0 and x <= input.viewW and y >= 0 and y <= input.viewH
end
Camera.methods.WorldToScreenPoint = function(self, point)
    local d = D(self, "WorldToScreenPoint")
    local x, y, depth = project(d, v3arg(point, "WorldToScreenPoint"))
    y -= E.guiInset
    return Vector3.new(x, y, depth), depth > 0 and x >= 0 and x <= input.viewW and y >= 0 and y <= input.viewH - E.guiInset
end
local function cameraRay(d, x, y, depth)
    local f = focal(d)
    local dir = d.props.CFrame:VectorToWorldSpace(Vector3.new(x - input.viewW / 2, input.viewH / 2 - y, -f)).Unit
    return E.Ray.new(d.props.CFrame.Position + dir * (depth or 0), dir)
end
Camera.methods.ViewportPointToRay = function(self, x, y, depth)
    local d = D(self, "ViewportPointToRay")
    if type(x) ~= "number" or type(y) ~= "number" then error("ViewportPointToRay: numbers expected", 2) end
    return cameraRay(d, x, y, depth)
end
Camera.methods.ScreenPointToRay = function(self, x, y, depth)
    local d = D(self, "ScreenPointToRay")
    if type(x) ~= "number" or type(y) ~= "number" then error("ScreenPointToRay: numbers expected", 2) end
    return cameraRay(d, x, y + E.guiInset, depth)
end
function E.viewportRay(x, y)
    local camera = data[services.Workspace].props.CurrentCamera
    if not camera then return E.Ray.new(Vector3.zero, -Vector3.zAxis) end
    return cameraRay(data[camera], x, y, 0)
end

---------------------------------------------------------------- welds
local welds = {}
local WeldConstraint = classes.WeldConstraint
local function reweld(inst, d)
    local a, b = d.props.Part0, d.props.Part1
    if d.follower and data[d.follower].follows == inst then data[d.follower].follows = nil end
    d.follower = nil
    if a and b and d.props.Enabled and not d.destroyed then
        d.rel = data[a].props.CFrame:ToObjectSpace(data[b].props.CFrame)
        welds[inst] = true
        data[b].follows = inst
        d.follower = b
    else
        welds[inst] = nil
    end
end
-- Part1 keeps its place relative to Part0 and follows it.
for _, k in { "Part0", "Part1", "Enabled" } do WeldConstraint.hooks[k] = reweld end
table.insert(E.destroyHooks, function(inst, d)
    if welds[inst] then
        welds[inst] = nil
        if d.follower and data[d.follower].follows == inst then data[d.follower].follows = nil end
    end
end)

---------------------------------------------------------------- humanoids
local humanoids = {}
local air = Enum.Material:FromName("Air") or Enum.Material.Plastic
local Humanoid = class("Humanoid", "Instance", {
    props = {
        Health = 100, MaxHealth = 100, WalkSpeed = 16, JumpPower = 50, JumpHeight = 7.2, UseJumpPower = true, HipHeight = 0, AutoRotate = true, Jump = false, Sit = false,
        PlatformStand = false, DisplayName = "", RigType = Enum.HumanoidRigType.R6, WalkToPoint = Vector3.zero, MaxSlopeAngle = 89, AutoJumpEnabled = true,
        DisplayDistanceType = Enum.HumanoidDisplayDistanceType.Viewer, HealthDisplayDistance = 100, NameDisplayDistance = 100, BreakJointsOnDeath = true, RequiresNeck = true,
    },
    refs = { WalkToPart = "BasePart", SeatPart = "Seat" },
    events = { "Died", "HealthChanged", "StateChanged", "Running", "Jumping", "FreeFalling", "MoveToFinished", "Touched", "Seated", "GettingUp", "PlatformStanding" },
    init = function(_, d)
        d.state, d.moveDirection, d.vy, d.grounded, d.disabledStates, d.speed = State.Running, Vector3.zero, 0, false, {}, 0
    end,
    cloned = function(_, d)
        d.state, d.moveDirection, d.vy, d.grounded, d.disabledStates, d.speed = State.Running, Vector3.zero, 0, false, {}, 0
    end,
})
local function rootOf(d)
    local model = d.parent
    if not model then return nil end
    for _, c in data[model].children do
        if data[c].props.Name == "HumanoidRootPart" and data[c].flat.isa.BasePart then return c end
    end
    return nil
end
Humanoid.getters.RootPart = function(_, d) return rootOf(d) end
Humanoid.getters.MoveDirection = function(_, d) return d.moveDirection end
Humanoid.getters.FloorMaterial = function(_, d) return if d.floor and not data[d.floor].destroyed and d.grounded then data[d.floor].props.Material else air end
local function setState(inst, d, new)
    local old = d.state
    if old == new then return end
    d.state = new
    emit(inst, "StateChanged", old, new)
    if old == State.Jumping then emit(inst, "Jumping", false) end
    if old == State.Freefall then emit(inst, "FreeFalling", false) end
    if new == State.Jumping then emit(inst, "Jumping", true) end
    if new == State.Freefall then emit(inst, "FreeFalling", true) end
    if new == State.GettingUp then emit(inst, "GettingUp", true) end
    if new == State.PlatformStanding or old == State.PlatformStanding then emit(inst, "PlatformStanding", new == State.PlatformStanding) end
end
local function die(inst, d)
    if d.dead then return end
    d.dead = true
    setState(inst, d, State.Dead)
    emit(inst, "Died")
    if E.humanoidDied then E.humanoidDied(inst, d) end
end
Humanoid.hooks.Health = function(inst, d, v, old)
    local clamped = math.clamp(v, 0, d.props.MaxHealth)
    if d.dead then clamped = 0 end
    d.props.Health = clamped
    if clamped ~= old then emit(inst, "HealthChanged", clamped) end
    if clamped <= 0 then die(inst, d) end
end
Humanoid.hooks.MaxHealth = function(inst, d, v)
    if d.props.Health > v then inst.Health = v end
end
Humanoid.hooks.PlatformStand = function(inst, d, v)
    if d.dead then return end
    setState(inst, d, if v then State.PlatformStanding else State.GettingUp)
end
Humanoid.methods.TakeDamage = function(self, amount)
    local d = D(self, "TakeDamage")
    if type(amount) ~= "number" then error(`TakeDamage: number expected, got {typeOf(amount)}`, 2) end
    -- A ForceField on the character blocks TakeDamage (but not setting Health directly).
    if d.parent and d.parent:FindFirstChildOfClass("ForceField") then return end
    self.Health = d.props.Health - amount
end
Humanoid.methods.GetState = function(self) return D(self, "GetState").state end
local function stateArg(v, what)
    local s = E.toEnum(State, v)
    if not s then error(`{what}: Enum.HumanoidStateType expected, got {typeOf(v)}`, 3) end
    return s
end
Humanoid.methods.ChangeState = function(self, state)
    local d = D(self, "ChangeState")
    state = stateArg(state, "ChangeState")
    if d.dead or d.disabledStates[state] then return end
    if state == State.Dead then
        self.Health = 0
    elseif state == State.Jumping then
        d.jumpNow = true
    else
        setState(self, d, state)
    end
end
Humanoid.methods.SetStateEnabled = function(self, state, enabled)
    local d = D(self, "SetStateEnabled")
    state = stateArg(state, "SetStateEnabled")
    if type(enabled) ~= "boolean" then error("SetStateEnabled: boolean expected", 2) end
    d.disabledStates[state] = if enabled then nil else true
end
Humanoid.methods.GetStateEnabled = function(self, state)
    local d = D(self, "GetStateEnabled")
    return not d.disabledStates[stateArg(state, "GetStateEnabled")]
end
Humanoid.methods.Move = function(self, direction, relativeToCamera)
    local d = D(self, "Move")
    v3arg(direction, "Move")
    if relativeToCamera then
        local camera = data[services.Workspace].props.CurrentCamera
        if camera then direction = data[camera].props.CFrame:VectorToWorldSpace(direction) end
    end
    local flat = Vector3.new(direction.X, 0, direction.Z)
    d.scriptMove = if flat.Magnitude > 1e-4 then flat.Unit * min(flat.Magnitude, 1) else nil
    d.walkTarget = nil
end
Humanoid.methods.MoveTo = function(self, position, part)
    local d = D(self, "MoveTo")
    v3arg(position, "MoveTo")
    if part ~= nil and not E.isA(part, "BasePart") then error("MoveTo: BasePart expected for the part", 2) end
    d.props.WalkToPoint, d.props.WalkToPart = position, part
    d.walkTarget, d.walkSince = position, pl.now()
end
local function unequip(d)
    local model = d.parent
    local player = model and services.Players:GetPlayerFromCharacter(model)
    for _, c in table.clone(if model then data[model].children else {}) do
        if data[c].flat.name == "Tool" then
            local backpack = player and player:FindFirstChildOfClass("Backpack")
            c.Parent = backpack or services.Workspace
        end
    end
end
Humanoid.methods.UnequipTools = function(self) unequip(D(self, "UnequipTools")) end
Humanoid.methods.EquipTool = function(self, tool)
    local d = D(self, "EquipTool")
    if not E.isA(tool, "Tool") then error("EquipTool: Tool expected", 2) end
    if not d.parent then return end
    unequip(d)
    tool.Parent = d.parent
end
table.insert(E.treeHooks, function(inst, d)
    if d.flat.name ~= "Humanoid" then return end
    humanoids[inst] = if not d.destroyed and inWorkspace(inst) then true else nil
end)
table.insert(E.destroyHooks, function(inst, d)
    humanoids[inst] = nil
    if d.rigOf then d.rigOf = nil end
end)

-- Animations have no keyframe data in the emulated game: a track keeps its playing state, speed
-- and time, and every track is one second long.
class("Animation", "Instance", { props = { AnimationId = "" } })
local Animator = class("Animator", "Instance", { events = { "AnimationPlayed" } })
local Track = class("AnimationTrack", "Instance", { creatable = false, props = { Looped = false, TimePosition = 0 }, refs = { Animation = "Animation" }, events = { "Stopped", "Ended", "DidLoop" } })
local playingTracks = {}
Track.getters.IsPlaying = function(_, d) return d.playing == true end
Track.getters.Length = function() return 1 end
Track.getters.Speed = function(_, d) return d.speed or 1 end
Track.getters.WeightCurrent = function(_, d) return if d.playing then d.weight or 1 else 0 end
Track.getters.WeightTarget = function(_, d) return if d.playing then d.weight or 1 else 0 end
Track.methods.Play = function(self, _, weight, speed)
    local d = D(self, "Play")
    d.props.TimePosition = 0
    d.playing, d.weight, d.speed = true, if type(weight) == "number" then weight else 1, if type(speed) == "number" then speed else 1
    playingTracks[self] = true
    if d.animator and not data[d.animator].destroyed then emit(d.animator, "AnimationPlayed", self) end
end
local function stopTrack(inst, d)
    if not d.playing then return end
    d.playing = false
    playingTracks[inst] = nil
    emit(inst, "Stopped")
    emit(inst, "Ended")
end
Track.methods.Stop = function(self) stopTrack(self, D(self, "Stop")) end
Track.methods.AdjustSpeed = function(self, speed)
    local d = D(self, "AdjustSpeed")
    d.speed = if speed == nil then 1 else speed
    if type(d.speed) ~= "number" then error("AdjustSpeed: number expected", 2) end
end
Track.methods.AdjustWeight = function(self, weight)
    local d = D(self, "AdjustWeight")
    d.weight = if weight == nil then 1 else weight
    if type(d.weight) ~= "number" then error("AdjustWeight: number expected", 2) end
end
Animator.methods.LoadAnimation = function(self, animation)
    D(self, "LoadAnimation")
    if not E.isA(animation, "Animation") then error("LoadAnimation: Animation expected", 2) end
    local track = E.create("AnimationTrack", { Name = data[animation].props.Name })
    local td = data[track]
    td.props.Animation, td.animator = animation, self
    data[self].tracks = data[self].tracks or setmetatable({}, { __mode = "k" })
    data[self].tracks[track] = true
    return track
end
Animator.methods.GetPlayingAnimationTracks = function(self)
    local out = {}
    for track in D(self, "GetPlayingAnimationTracks").tracks or {} do
        if data[track].playing then out[#out + 1] = track end
    end
    table.sort(out, function(a, b) return data[a].id < data[b].id end)
    return out
end
Humanoid.methods.LoadAnimation = function(self, animation)
    D(self, "LoadAnimation")
    local animator = self:FindFirstChildOfClass("Animator") or E.create("Animator", nil, self)
    return animator:LoadAnimation(animation)
end
Humanoid.methods.GetPlayingAnimationTracks = function(self)
    D(self, "GetPlayingAnimationTracks")
    local animator = self:FindFirstChildOfClass("Animator")
    return if animator then animator:GetPlayingAnimationTracks() else {}
end
table.insert(E.destroyHooks, function(inst) playingTracks[inst] = nil end)

-- The solid parts a body (a character or a loose part) can run into.
local function solids(skipRig, skipPart, group)
    local out = {}
    for part in parts do
        local d = data[part]
        if part ~= skipPart and d.props.CanCollide and (skipRig == nil or d.rigOf ~= skipRig) and E.collidable(group, d.props.CollisionGroup) then out[#out + 1] = d end
    end
    return out
end

local FOOT = 3 -- root centre to the soles, before HipHeight
local function sit(inst, d, root, seat)
    local sd = data[seat]
    d.props.SeatPart = seat
    sd.props.Occupant = inst
    E.notify(seat, sd, "Occupant")
    d.props.Sit = true
    d.vy = 0
    E.setCFrame(root, data[root], sd.props.CFrame * CFrame.new(0, sd.props.Size.Y / 2 + 1.5, 0))
    setState(inst, d, State.Seated)
    emit(inst, "Seated", true, seat)
end
local function stand(inst, d)
    local seat = d.props.SeatPart
    if not seat then return end
    d.props.SeatPart = nil
    d.props.Sit = false
    d.seatCooldown = pl.now() + 1
    if not data[seat].destroyed then
        data[seat].props.Occupant = nil
        E.notify(seat, data[seat], "Occupant")
    end
    emit(inst, "Seated", false, nil)
end
Humanoid.hooks.Sit = function(inst, d, v)
    if not v then
        stand(inst, d)
        if not d.dead then setState(inst, d, State.Running) end
    end
end

local function stepHumanoid(inst, d, dt, gravity)
    local model = d.parent
    local root = rootOf(d)
    if not root then return end
    local rd = data[root]
    -- The rest of the character is carried rigidly by the root part.
    local list = E.modelParts(model)
    if d.rigRoot ~= root or d.rigCount ~= #list then
        d.rigRoot, d.rigCount, d.rig = root, #list, {}
        for _, p in list do
            data[p].rigOf = inst
            if p ~= root then d.rig[p] = rd.props.CFrame:ToObjectSpace(data[p].props.CFrame) end
        end
    end
    local p = d.props
    local cf = rd.props.CFrame
    local x, y, z = cf.X, cf.Y, cf.Z
    local wish = Vector3.zero
    local jump = false
    if not d.dead and d.state ~= State.Physics and d.state ~= State.PlatformStanding then
        if d.walkTarget then
            local to = Vector3.new(d.walkTarget.X - x, 0, d.walkTarget.Z - z)
            if to.Magnitude < 1 then
                d.walkTarget = nil
                emit(inst, "MoveToFinished", true)
            elseif pl.now() - d.walkSince > 8 then
                d.walkTarget = nil
                emit(inst, "MoveToFinished", false)
            else
                wish = to.Unit
            end
        end
        if d.control then
            local c = d.control
            if c.move.Magnitude > 1e-3 then
                wish = c.move
                if d.walkTarget then
                    d.walkTarget = nil
                    emit(inst, "MoveToFinished", false)
                end
            end
            jump = c.jump
        end
        if wish == Vector3.zero and d.scriptMove then wish = d.scriptMove end
        if p.Jump then
            jump = true
            p.Jump = false
        end
        if d.jumpNow then jump = true end
    end
    d.jumpNow = nil
    d.moveDirection = wish
    if rd.props.Anchored then return end

    if d.state == State.Seated then
        local seat = p.SeatPart
        if jump or not seat or data[seat].destroyed or not parts[seat] then
            stand(inst, d)
            d.vy = if jump then 30 else 0
            setState(inst, d, State.Freefall)
            y += 1
        else
            E.setCFrame(root, rd, data[seat].props.CFrame * CFrame.new(0, data[seat].props.Size.Y / 2 + 1.5, 0))
            for limb, offset in d.rig do
                if not data[limb].destroyed then E.setCFrame(limb, data[limb], rd.props.CFrame * offset) end
            end
            return
        end
    end

    local foot = FOOT + p.HipHeight
    local speed = p.WalkSpeed
    local vx, vz = wish.X * speed, wish.Z * speed
    if jump and d.grounded and not d.disabledStates[State.Jumping] then
        d.vy = if p.UseJumpPower then p.JumpPower else math.sqrt(2 * gravity * p.JumpHeight)
        d.grounded = false
        setState(inst, d, State.Jumping)
    end
    if not d.grounded then d.vy -= gravity * dt end
    local world = solids(inst, nil, rd.props.CollisionGroup)
    local travel = max(abs(vx), abs(d.vy), abs(vz)) * dt
    local steps = math.clamp(math.ceil(travel / 0.4), 1, 10)
    local sdt = dt / steps
    local grounded, floorPart = false, nil
    for _ = 1, steps do
        x += vx * sdt
        y += d.vy * sdt
        z += vz * sdt
        grounded, floorPart = false, nil
        for _, od in world do
            local b = box(od)
            local lowY, highY = y - foot, y + 2
            if x + 1 > b[1] and x - 1 < b[4] and z + 1 > b[3] and z - 1 < b[6] and highY > b[2] and lowY < b[5] + 0.05 then
                local up = b[5] - lowY       -- how far the soles are below the top
                local down = highY - b[2]
                local px = min(x + 1 - b[1], b[4] - (x - 1))
                local pz = min(z + 1 - b[3], b[6] - (z - 1))
                if up <= 0.05 then
                    -- Standing on it.
                    if d.vy <= 0 then grounded, floorPart = true, od end
                elseif up <= 1.2 and d.vy <= 0.01 then
                    -- A low step: walk up onto it.
                    y = b[5] + foot
                    d.vy = 0
                    grounded, floorPart = true, od
                elseif up < px and up < pz and up < down then
                    y = b[5] + foot
                    if d.vy < 0 then d.vy = 0 end
                    grounded, floorPart = true, od
                elseif down < px and down < pz then
                    y = b[2] - 2
                    if d.vy > 0 then d.vy = 0 end
                elseif px < pz then
                    x = if x < (b[1] + b[4]) / 2 then b[1] - 1 else b[4] + 1
                else
                    z = if z < (b[3] + b[6]) / 2 then b[3] - 1 else b[6] + 1
                end
            end
        end
        if grounded and d.vy < 0 then d.vy = 0 end
    end
    local landed = grounded and not d.grounded
    d.grounded = grounded
    d.floor = nil
    if floorPart then
        for part in parts do
            if data[part] == floorPart then d.floor = part break end
        end
    end
    -- Sit on a seat when walking onto it.
    if d.floor and data[d.floor].flat.isa.Seat and not d.dead and not data[d.floor].props.Disabled and not data[d.floor].props.Occupant and pl.now() > (d.seatCooldown or 0) and not d.disabledStates[State.Seated] then
        sit(inst, d, root, d.floor)
        return
    end
    local yaw = d.yaw
    if yaw == nil then
        local look = cf.LookVector
        yaw = math.atan2(-look.X, -look.Z)
    end
    if p.AutoRotate and wish.Magnitude > 1e-3 and not d.dead then
        local target = math.atan2(-wish.X, -wish.Z)
        local diff = (target - yaw + math.pi) % (2 * math.pi) - math.pi
        yaw += diff * min(1, dt * 12)
    end
    d.yaw = yaw
    local new = CFrame.new(x, y, z) * CFrame.Angles(0, yaw, 0)
    if new ~= cf then
        rd.props.CFrame = new
        rd.moved = true
    end
    rd.props.AssemblyLinearVelocity = Vector3.new(vx, d.vy, vz)
    for limb, offset in d.rig do
        local ld = data[limb]
        if not ld.destroyed and (rd.moved or ld.moved) then
            ld.props.CFrame = rd.props.CFrame * offset
            ld.moved = true
        end
    end
    if not d.dead and d.state ~= State.Physics and d.state ~= State.PlatformStanding then
        if grounded then
            if landed and (d.state == State.Freefall or d.state == State.Jumping) then
                setState(inst, d, State.Landed)
            elseif d.state ~= State.Running and d.state ~= State.Jumping then
                setState(inst, d, State.Running)
            end
        elseif d.state == State.Jumping then
            if d.vy <= 0 then setState(inst, d, State.Freefall) end
        elseif d.state ~= State.Freefall and d.vy < -2 then
            setState(inst, d, State.Freefall)
        end
        local moving = if grounded then Vector3.new(vx, 0, vz).Magnitude else 0
        if abs(moving - d.speed) > 0.1 then
            d.speed = moving
            emit(inst, "Running", moving)
        end
        -- Health comes back at 1% of MaxHealth a second, as the default Health script does it.
        if p.Health > 0 and p.Health < p.MaxHealth then
            d.regen = (d.regen or 0) + dt
            if d.regen >= 1 then
                d.regen -= 1
                inst.Health = min(p.MaxHealth, p.Health + p.MaxHealth * 0.01)
            end
        end
    end
    if y < data[services.Workspace].props.FallenPartsDestroyHeight and not d.dead then inst.Health = 0 end
end

---------------------------------------------------------------- loose parts and touching
local function stepParts(dt, gravity)
    local floorY = data[services.Workspace].props.FallenPartsDestroyHeight
    local fallen
    for part in parts do
        local d = data[part]
        local p = d.props
        if not p.Anchored and not d.rigOf and not d.follows and not (d.resting and d.restStir == stir) then
            local v = p.AssemblyLinearVelocity
            local vx, vy, vz = v.X, v.Y - gravity * dt, v.Z
            local cf = p.CFrame
            local x, y, z = cf.X, cf.Y, cf.Z
            local b0 = box(d)
            local hx, hy, hz = (b0[4] - b0[1]) / 2, (b0[5] - b0[2]) / 2, (b0[6] - b0[3]) / 2
            local world = if p.CanCollide then solids(nil, part, p.CollisionGroup) else {}
            local steps = math.clamp(math.ceil(max(abs(vx), abs(vy), abs(vz)) * dt / 0.4), 1, 10)
            local sdt = dt / steps
            local grounded = false
            for _ = 1, steps do
                x += vx * sdt
                y += vy * sdt
                z += vz * sdt
                for _, od in world do
                    local b = box(od)
                    if x + hx > b[1] and x - hx < b[4] and y + hy > b[2] and y - hy < b[5] and z + hz > b[3] and z - hz < b[6] then
                        local px = min(x + hx - b[1], b[4] - (x - hx))
                        local py = min(y + hy - b[2], b[5] - (y - hy))
                        local pz = min(z + hz - b[3], b[6] - (z - hz))
                        if py <= px and py <= pz then
                            if y > (b[2] + b[5]) / 2 then
                                y = b[5] + hy
                                grounded = true
                                if vy < 0 then vy = 0 end
                            else
                                y = b[2] - hy
                                if vy > 0 then vy = 0 end
                            end
                        elseif px <= pz then
                            x = if x < (b[1] + b[4]) / 2 then b[1] - hx else b[4] + hx
                            vx = 0
                        else
                            z = if z < (b[3] + b[6]) / 2 then b[3] - hz else b[6] + hz
                            vz = 0
                        end
                    end
                end
            end
            if grounded then
                local keep = max(0, 1 - 6 * dt)
                vx *= keep
                vz *= keep
            end
            local spin = p.AssemblyAngularVelocity
            local rotation = cf.Rotation
            if spin.Magnitude > 1e-4 and not grounded then rotation = CFrame.fromAxisAngle(spin.Unit, spin.Magnitude * dt) * rotation end
            local new = rotation + Vector3.new(x, y, z)
            local still = grounded and abs(vx) < 0.05 and abs(vz) < 0.05 and abs(vy) < 0.05
            if still then vx, vy, vz = 0, 0, 0 end
            p.AssemblyLinearVelocity = Vector3.new(vx, vy, vz)
            if new ~= cf then
                p.CFrame = new
                d.moved = true
                if not still then stir += 1 end
            end
            if still then d.resting, d.restStir = true, stir end
            if y < floorY then
                fallen = fallen or {}
                fallen[#fallen + 1] = part
            end
        end
    end
    for _, part in fallen or {} do E.destroy(part) end
    for weld in welds do
        local d = data[weld]
        local a, b = d.props.Part0, d.props.Part1
        if a and b and (data[a].moved or data[b].moved) then
            local target = data[a].props.CFrame * d.rel
            if data[b].props.CFrame ~= target then
                data[b].props.CFrame = target
                data[b].moved = true
            end
        end
    end
end

local function stepTouches()
    local moved = {}
    for part in parts do
        if data[part].moved then moved[#moved + 1] = part end
    end
    for _, part in moved do
        local d = data[part]
        if d.props.CanTouch and not d.destroyed then
            local b = box(d)
            local now = {}
            for other in parts do
                local od = data[other]
                -- Two anchored parts never touch, as in Roblox.
                if other ~= part and od.props.CanTouch and not (d.rigOf and d.rigOf == od.rigOf) and not (d.props.Anchored and od.props.Anchored) then
                    local o = box(od)
                    if b[1] <= o[4] + 0.05 and b[4] >= o[1] - 0.05 and b[2] <= o[5] + 0.05 and b[5] >= o[2] - 0.05 and b[3] <= o[6] + 0.05 and b[6] >= o[3] - 0.05 then now[other] = true end
                end
            end
            local before = d.touching or {}
            d.touching = now
            for other in before do
                if not now[other] and not data[other].destroyed then
                    local od = data[other]
                    if od.touching then od.touching[part] = nil end
                    emit(part, "TouchEnded", other)
                    emit(other, "TouchEnded", part)
                end
            end
            for other in now do
                if not before[other] then
                    local od = data[other]
                    od.touching = od.touching or {}
                    od.touching[part] = true
                    emit(part, "Touched", other)
                    if not od.destroyed and not d.destroyed then emit(other, "Touched", part) end
                    if d.rigOf and not data[d.rigOf].destroyed then emit(d.rigOf, "Touched", other, part) end
                    if od.rigOf and not data[od.rigOf].destroyed then emit(od.rigOf, "Touched", part, other) end
                end
            end
        end
    end
    for _, part in moved do data[part].moved = false end
end
classes.BasePart.methods.GetTouchingParts = function(self)
    local out = {}
    for other in D(self, "GetTouchingParts").touching or {} do out[#out + 1] = other end
    table.sort(out, function(a, b) return data[a].id < data[b].id end)
    return out
end

---------------------------------------------------------------- tools
local Tool = class("Tool", "Model", { props = { Enabled = true, RequiresHandle = true, CanBeDropped = true, ToolTip = "", ManualActivationOnly = false }, events = { "Equipped", "Unequipped", "Activated", "Deactivated" } })
local function holder(d)
    local parent = d.parent
    if parent and data[parent].flat.name == "Model" and parent:FindFirstChildOfClass("Humanoid") then return parent end
    return nil
end
table.insert(E.treeHooks, function(inst, d)
    if d.flat.name ~= "Tool" then return end
    local now = if d.destroyed then nil else holder(d)
    if now == d.heldBy then return end
    local was = d.heldBy
    d.heldBy = now
    if was then emit(inst, "Unequipped") end
    if now then
        local handle, arm = inst:FindFirstChild("Handle"), now:FindFirstChild("Right Arm")
        if handle and arm and data[handle].flat.isa.BasePart then E.setCFrame(handle, data[handle], data[arm].props.CFrame * CFrame.new(0, -1, -1)) end
        emit(inst, "Equipped", E.mouse)
    end
end)
Tool.methods.Activate = function(self)
    local d = D(self, "Activate")
    if d.props.Enabled and d.heldBy then emit(self, "Activated") end
end
Tool.methods.Deactivate = function(self)
    local d = D(self, "Deactivate")
    if d.heldBy then emit(self, "Deactivated") end
end
local function heldTool()
    local character = E.player and data[E.player].props.Character
    return character and character:FindFirstChildOfClass("Tool")
end
table.insert(E.inputHooks, function(obj, began, processed)
    if processed or not E.player then return end
    if obj.UserInputType == Enum.UserInputType.MouseButton1 then
        local tool = heldTool()
        if tool and not data[tool].props.ManualActivationOnly then
            if began then tool:Activate() else tool:Deactivate() end
        end
    elseif began and obj.UserInputType == Enum.UserInputType.Keyboard then
        -- Number keys pick a tool from the backpack, as the default backpack does.
        local slot = table.find({ "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine" }, obj.KeyCode.Name)
        local character = data[E.player].props.Character
        local humanoid = character and character:FindFirstChildOfClass("Humanoid")
        if not slot or not humanoid or data[humanoid].dead then return end
        local tools = {}
        local held = heldTool()
        if held then tools[1] = held end
        local backpack = E.player:FindFirstChildOfClass("Backpack")
        for _, c in if backpack then data[backpack].children else {} do
            if data[c].flat.name == "Tool" then tools[#tools + 1] = c end
        end
        table.sort(tools, function(a, b) return data[a].id < data[b].id end)
        local pick = tools[slot]
        if not pick then return end
        if pick == held then humanoid:UnequipTools() else humanoid:EquipTool(pick) end
    end
end)

---------------------------------------------------------------- proximity prompts
local PromptService = class("ProximityPromptService", "Instance", { service = true, props = { Enabled = true, MaxPromptsVisible = 16 }, events = { "PromptShown", "PromptHidden", "PromptTriggered", "PromptTriggerEnded", "PromptButtonHoldBegan", "PromptButtonHoldEnded" } })
local Prompt = class("ProximityPrompt", "Instance", {
    props = { ActionText = "Interact", ObjectText = "", KeyboardKeyCode = Enum.KeyCode.E, GamepadKeyCode = Enum.KeyCode.ButtonX, HoldDuration = 0, MaxActivationDistance = 10, Enabled = true, RequiresLineOfSight = true, ClickablePrompt = true },
    events = { "PromptShown", "PromptHidden", "Triggered", "TriggerEnded", "PromptButtonHoldBegan", "PromptButtonHoldEnded" },
})
local prompts = {}
table.insert(E.treeHooks, function(inst, d)
    if d.flat.name ~= "ProximityPrompt" then return end
    prompts[inst] = if not d.destroyed and inWorkspace(inst) then true else nil
end)
local function promptPosition(d)
    local parent = d.parent
    if not parent then return nil end
    local pd = data[parent]
    if pd.flat.isa.BasePart then return pd.props.CFrame.Position end
    if pd.flat.name == "Attachment" then return parent.WorldPosition end
    if pd.flat.isa.Model then return parent:GetPivot().Position end
    return nil
end
local function both(inst, event, ...)
    emit(inst, event, ...)
    emit(services.ProximityPromptService, if event == "Triggered" then "PromptTriggered" elseif event == "TriggerEnded" then "PromptTriggerEnded" else event, inst, ...)
end
local function holdEnd(inst, d)
    if not d.holding then return end
    d.holding = nil
    both(inst, "PromptButtonHoldEnded", E.player)
    if d.triggered then
        d.triggered = nil
        both(inst, "TriggerEnded", E.player)
    end
end
local function holdBegin(inst, d)
    if d.holding or not d.shown then return end
    d.holding = pl.now()
    both(inst, "PromptButtonHoldBegan", E.player)
    if d.props.HoldDuration <= 0 then
        d.triggered = true
        both(inst, "Triggered", E.player)
    end
end
Prompt.methods.InputHoldBegin = function(self) holdBegin(self, D(self, "InputHoldBegin")) end
Prompt.methods.InputHoldEnd = function(self) holdEnd(self, D(self, "InputHoldEnd")) end
table.insert(E.destroyHooks, function(inst) prompts[inst] = nil end)
local function stepPrompts()
    local character = E.player and data[E.player].props.Character
    local root = character and character:FindFirstChild("HumanoidRootPart")
    local enabled = data[services.ProximityPromptService].props.Enabled
    for inst in prompts do
        local d = data[inst]
        local at = promptPosition(d)
        local near = false
        if root and at and enabled and d.props.Enabled then
            local from = data[root].props.CFrame.Position
            near = (at - from).Magnitude <= d.props.MaxActivationDistance
            if near and d.props.RequiresLineOfSight then
                local params = E.RaycastParams.new()
                params.FilterDescendantsInstances = { character, d.parent }
                near = E.raycast(from, at - from, params) == nil
            end
        end
        if near and not d.shown then
            d.shown = true
            both(inst, "PromptShown")
        elseif not near and d.shown then
            holdEnd(inst, d)
            d.shown = nil
            both(inst, "PromptHidden")
        end
        if d.holding and not d.triggered and pl.now() - d.holding >= d.props.HoldDuration then
            d.triggered = true
            both(inst, "Triggered", E.player)
        end
    end
end
table.insert(E.inputHooks, function(obj, began, processed)
    if processed then return end
    for inst in prompts do
        local d = data[inst]
        if obj.KeyCode == d.props.KeyboardKeyCode or obj.KeyCode == d.props.GamepadKeyCode then
            if began then holdBegin(inst, d) else holdEnd(inst, d) end
        end
    end
end)

---------------------------------------------------------------- chat
local TextChat = class("TextChatService", "Instance", { service = true, props = { ChatVersion = Enum.ChatVersion.TextChatService, CreateDefaultTextChannels = true, CreateDefaultCommands = false }, events = { "MessageReceived", "SendingMessage" } })
class("TextSource", "Instance", { creatable = false, props = { UserId = 0, CanSend = true } })
local Channel = class("TextChannel", "Instance", { events = { "MessageReceived" } })
local Message = E.typed("TextChatMessage")
local messageId = 0
local function message(channel, source, text, metadata)
    messageId += 1
    local prefix = ""
    if source then
        local player = services.Players:GetPlayerByUserId(data[source].props.UserId)
        prefix = (if player then data[player].props.DisplayName else data[source].props.Name) .. ":"
    end
    return table.freeze(setmetatable({ Text = text, TextSource = source, TextChannel = channel, MessageId = tostring(messageId), Status = Enum.TextChatMessageStatus.Success, Timestamp = E.DateTime.now(), PrefixText = prefix, Metadata = metadata or "" }, Message))
end
Channel.methods.SendAsync = function(self, text, metadata)
    D(self, "SendAsync")
    E.clientOnly("SendAsync")
    if type(text) ~= "string" then error(`SendAsync: string expected, got {typeOf(text)}`, 2) end
    local source
    for _, c in data[self].children do
        if data[c].flat.name == "TextSource" and E.player and data[c].props.UserId == data[E.player].props.UserId then source = c end
    end
    if not source or not data[source].props.CanSend then error("SendAsync: the local player cannot send messages in this channel", 2) end
    local msg = message(self, source, text, metadata)
    emit(services.TextChatService, "SendingMessage", msg)
    task.wait()
    pl.log("info", `[Chat] {msg.PrefixText} {text}`)
    emit(self, "MessageReceived", msg)
    emit(services.TextChatService, "MessageReceived", msg)
    if E.player then emit(E.player, "Chatted", text) end
    return msg
end
Channel.methods.DisplaySystemMessage = function(self, text, metadata)
    D(self, "DisplaySystemMessage")
    E.clientOnly("DisplaySystemMessage")
    if type(text) ~= "string" then error(`DisplaySystemMessage: string expected, got {typeOf(text)}`, 2) end
    local msg = message(self, nil, text, metadata)
    pl.log("info", `[Chat] {text}`)
    emit(self, "MessageReceived", msg)
    emit(services.TextChatService, "MessageReceived", msg)
    return msg
end
Channel.methods.AddUserAsync = function(self, userId)
    D(self, "AddUserAsync")
    E.serverOnly("AddUserAsync")
    local player = services.Players:GetPlayerByUserId(userId)
    if not player then return nil, false end
    for _, c in data[self].children do
        if data[c].flat.name == "TextSource" and data[c].props.UserId == userId then return c, true end
    end
    local source = E.create("TextSource", { Name = data[player].props.Name })
    data[source].props.UserId = userId
    source.Parent = self
    return source, true
end

---------------------------------------------------------------- running scripts
local startQueue = {}
local scriptsRunning = 0
local clientHomes = { PlayerScripts = true, PlayerGui = true, Backpack = true, ReplicatedFirst = true }
local function wantRun(inst, d)
    if d.destroyed or not d.props.Enabled then return nil end
    local homes = {}
    local a, top = d.parent, nil
    while a and a ~= E.game do
        homes[data[a].flat.name] = true
        top = a
        a = data[a].parent
    end
    if a ~= E.game then return nil end
    if homes.StarterGui or homes.StarterPack or homes.StarterPlayer or homes.StarterPlayerScripts or homes.StarterCharacterScripts then return nil end
    local context = d.props.RunContext.Name
    local inCharacter = false
    local character = E.player and data[E.player].props.Character
    if character then inCharacter = inst:IsDescendantOf(character) end
    local clientHome = inCharacter or homes.PlayerScripts or homes.PlayerGui or homes.Backpack or homes.ReplicatedFirst
    if d.flat.name == "LocalScript" then return if clientHome then "client" else nil end
    if context == "Client" then return if clientHome or homes.Workspace or homes.ReplicatedStorage then "client" else nil end
    if context == "Server" then return if homes.ServerStorage or homes.Player then nil else "server" end
    return if (homes.Workspace or homes.ServerScriptService) and not homes.Player then "server" else nil
end
local function reconsider(inst, d)
    if not d.flat.isa.BaseScript then return end
    local want = wantRun(inst, d)
    if d.ctx and (not want or d.ctx.side ~= want) then
        E.killContext(d.ctx)
        d.ctx = nil
        scriptsRunning -= 1
    end
    if want and not d.ctx then
        d.ctx = E.newContext(inst, want)
        scriptsRunning += 1
        startQueue[#startQueue + 1] = { inst = inst, ctx = d.ctx }
    end
end
table.insert(E.treeHooks, reconsider)
table.insert(E.destroyHooks, reconsider)
classes.BaseScript.hooks.Enabled = reconsider
local function runQueued()
    local guard = 0
    while #startQueue > 0 and guard < 50 do
        guard += 1
        local batch = startQueue
        startQueue = {}
        for _, item in batch do
            local d = data[item.inst]
            if d.ctx == item.ctx and not item.ctx.dead then
                local fn, err = E.compileScript(item.inst)
                if fn then E.start(item.ctx, fn) else pl.log("error", tostring(err)) end
            end
        end
    end
end

---------------------------------------------------------------- the player and their character
local function cloneInto(from, to, mark)
    for _, c in data[from].children do
        local copy = c:Clone()
        if copy then
            data[copy].fromStarter = mark
            copy.Parent = to
        end
    end
end
local function limb(model, name, size, offset, root, color, collide)
    local part = E.create("Part", { Name = name, Size = size, Color = color, CanCollide = collide, CFrame = root * offset })
    part.Parent = model
    return part
end
local function spawnPoint(player)
    local pd = data[player]
    local chosen = pd.props.RespawnLocation
    if not chosen or not parts[chosen] then
        local options = {}
        for part in parts do
            local d = data[part]
            if d.flat.name == "SpawnLocation" and d.props.Enabled and (d.props.Neutral or d.props.TeamColor == pd.props.TeamColor) then options[#options + 1] = part end
        end
        table.sort(options, function(a, b) return data[a].id < data[b].id end)
        chosen = options[1]
    end
    if not chosen then return CFrame.new(0, FOOT + 2, 0), 0 end
    local b = box(data[chosen])
    return CFrame.new((b[1] + b[4]) / 2, b[5] + FOOT + 0.1, (b[3] + b[6]) / 2), data[chosen].props.Duration
end
function E.loadCharacter(player)
    local pd = data[player]
    if pd.destroyed then return end
    local old = pd.props.Character
    if old then
        emit(player, "CharacterRemoving", old)
        E.destroy(old)
    end
    local backpack, gui = player:FindFirstChildOfClass("Backpack"), player:FindFirstChildOfClass("PlayerGui")
    if backpack then
        backpack:ClearAllChildren()
        cloneInto(services.StarterPack, backpack, true)
    end
    if gui then
        local keep = {}
        for _, c in table.clone(data[gui].children) do
            local cd = data[c]
            if cd.fromStarter then
                if cd.flat.isa.LayerCollector and not cd.props.ResetOnSpawn then keep[cd.props.Name] = true else E.destroy(c) end
            end
        end
        for _, c in data[services.StarterGui].children do
            if not keep[data[c].props.Name] then
                local copy = c:Clone()
                if copy then
                    data[copy].fromStarter = true
                    copy.Parent = gui
                end
            end
        end
    end
    local at, shield = spawnPoint(player)
    local starter = data[services.StarterPlayer].props
    local model = E.create("Model", { Name = pd.props.Name })
    local skin, shirt, trousers = Color3.fromRGB(245, 205, 48), Color3.fromRGB(13, 105, 172), Color3.fromRGB(75, 151, 75)
    local root = limb(model, "HumanoidRootPart", Vector3.new(2, 2, 1), CFrame.identity, at, shirt, false)
    data[root].props.Transparency = 1
    limb(model, "Torso", Vector3.new(2, 2, 1), CFrame.identity, at, shirt, true)
    limb(model, "Head", Vector3.new(2, 1, 1), CFrame.new(0, 1.5, 0), at, skin, true)
    limb(model, "Left Arm", Vector3.new(1, 2, 1), CFrame.new(-1.5, 0, 0), at, skin, false)
    limb(model, "Right Arm", Vector3.new(1, 2, 1), CFrame.new(1.5, 0, 0), at, skin, false)
    limb(model, "Left Leg", Vector3.new(1, 2, 1), CFrame.new(-0.5, -2, 0), at, trousers, false)
    limb(model, "Right Leg", Vector3.new(1, 2, 1), CFrame.new(0.5, -2, 0), at, trousers, false)
    data[model].props.PrimaryPart = root
    local humanoid = E.create("Humanoid", { DisplayName = pd.props.DisplayName, WalkSpeed = starter.CharacterWalkSpeed, JumpPower = starter.CharacterJumpPower, JumpHeight = starter.CharacterJumpHeight, UseJumpPower = starter.CharacterUseJumpPower })
    E.create("Animator", nil, humanoid)
    humanoid.Parent = model
    if shield > 0 then
        local field = E.create("ForceField", nil, model)
        E.after(shield, function() E.destroy(field) end)
    end
    local scripts = services.StarterPlayer:FindFirstChildOfClass("StarterCharacterScripts")
    if scripts then cloneInto(scripts, model, true) end
    pd.props.Character = model
    model.Parent = services.Workspace
    E.notify(player, pd, "Character")
    local camera = data[services.Workspace].props.CurrentCamera
    if camera and player == E.player then camera.CameraSubject = humanoid end
    emit(player, "CharacterAdded", model)
    emit(player, "CharacterAppearanceLoaded", model)
    -- Scripts in the character start now that it is the player's character.
    for _, c in E.descendants(model) do reconsider(c, data[c]) end
end
function E.humanoidDied(humanoid, d)
    local model = d.parent
    local player = model and services.Players:GetPlayerFromCharacter(model)
    if not player then return end
    E.after(data[services.Players].props.RespawnTime, function()
        if not data[player].destroyed and data[player].props.Character == model and data[services.Players].props.CharacterAutoLoads then E.loadCharacter(player) end
    end)
end
function E.removePlayer(player)
    local pd = data[player]
    if pd.destroyed then return end
    emit(services.Players, "PlayerRemoving", player)
    local character = pd.props.Character
    if character then
        emit(player, "CharacterRemoving", character)
        E.destroy(character)
    end
    if E.player == player then E.player = nil end
    E.destroy(player)
end
local function addPlayer()
    local player = E.create("Player", { Name = "Player1" })
    for _, name in { "PlayerGui", "Backpack", "PlayerScripts", "StarterGear" } do E.create(name, nil, player) end
    E.player = player
    E.mouse = E.create("Mouse")
    player.Parent = services.Players
    local scripts = services.StarterPlayer:FindFirstChildOfClass("StarterPlayerScripts")
    if scripts then cloneInto(scripts, player:FindFirstChildOfClass("PlayerScripts"), true) end
    for _, channel in data[services.TextChatService:FindFirstChild("TextChannels")].children do
        local source = E.create("TextSource", { Name = "Player1" })
        data[source].props.UserId = data[player].props.UserId
        source.Parent = channel
    end
    emit(services.Players, "PlayerAdded", player)
    E.flushDeferred()
    if data[services.Players].props.CharacterAutoLoads then E.loadCharacter(player) end
end

---------------------------------------------------------------- the default camera and controls
local orbit = { yaw = 0, pitch = -0.35, distance = 12.5 }
local function stepControls(dt)
    local camera = data[services.Workspace].props.CurrentCamera
    local cd = camera and data[camera]
    local typing = input.focused ~= nil
    local kind = cd and cd.props.CameraType.Name
    if cd and kind ~= "Scriptable" then
        local subject = cd.props.CameraSubject
        local focus
        if subject and not data[subject].destroyed then
            if data[subject].flat.name == "Humanoid" then
                local root = rootOf(data[subject])
                if root then focus = data[root].props.CFrame.Position + Vector3.new(0, 1.5, 0) end
            elseif data[subject].flat.isa.BasePart then
                focus = data[subject].props.CFrame.Position
            end
        end
        if pl.down(0x02) then
            orbit.yaw -= input.frameDelta.X * 0.008
            orbit.pitch -= input.frameDelta.Y * 0.008
        end
        orbit.yaw -= input.rx * 2.5 * dt
        orbit.pitch += input.ry * 1.5 * dt
        if not typing then
            if pl.down(0x25) then orbit.yaw += 2 * dt end
            if pl.down(0x27) then orbit.yaw -= 2 * dt end
            if pl.down(0x49) then orbit.distance -= 20 * dt end
            if pl.down(0x4F) then orbit.distance += 20 * dt end
        end
        orbit.pitch = math.clamp(orbit.pitch, -1.4, 1.4)
        local player = E.player and data[E.player].props
        orbit.distance = math.clamp(orbit.distance, if player then max(player.CameraMinZoomDistance, 0.5) else 0.5, if player then player.CameraMaxZoomDistance else 128)
        if focus and kind ~= "Fixed" then
            local new
            if kind == "Watch" then
                new = CFrame.lookAt(cd.props.CFrame.Position, focus)
            else
                local back = CFrame.Angles(0, orbit.yaw, 0) * CFrame.Angles(orbit.pitch, 0, 0) * Vector3.new(0, 0, orbit.distance)
                new = CFrame.lookAt(focus + back, focus)
            end
            if new ~= cd.props.CFrame then
                cd.props.CFrame = new
                E.notify(camera, cd, "CFrame")
            end
            cd.props.Focus = CFrame.new(focus)
        end
    end
    -- The player's own character walks from the keyboard and the left stick.
    local character = E.player and data[E.player].props.Character
    local humanoid = character and character:FindFirstChildOfClass("Humanoid")
    if not humanoid then return end
    local fx, fz = 0, 0
    if not typing then
        if pl.down(0x57) or pl.down(0x26) then fz -= 1 end
        if pl.down(0x53) or pl.down(0x28) then fz += 1 end
        if pl.down(0x41) then fx -= 1 end
        if pl.down(0x44) then fx += 1 end
    end
    if abs(input.lx) > 0.2 or abs(input.ly) > 0.2 then fx, fz = fx + input.lx, fz - input.ly end
    local move = Vector3.zero
    if fx ~= 0 or fz ~= 0 then
        local look = if cd then cd.props.CFrame.LookVector else -Vector3.zAxis
        local forward = Vector3.new(look.X, 0, look.Z)
        forward = if forward.Magnitude > 1e-3 then forward.Unit else -Vector3.zAxis
        local right = Vector3.new(-forward.Z, 0, forward.X)
        move = right * fx + forward * -fz
        if move.Magnitude > 1 then move = move.Unit end
    end
    data[humanoid].control = { move = move, jump = (not typing and pl.down(0x20)) or E.padJump() }
end
do
    local bit
    for i, name in pl.pad_names do
        if name == "A" then bit = i - 1 end
    end
    function E.padJump() return bit ~= nil and bit32.band(input.pad, bit32.lshift(1, bit)) ~= 0 end
end

---------------------------------------------------------------- the frame
local lastFrame, lastPublish, frames = nil, -1, 0
local Run
local function renderSteps(dt)
    for _, step in table.clone(E.renderSteps) do
        if step.ctx and step.ctx.dead then
            local i = table.find(E.renderSteps, step)
            if i then table.remove(E.renderSteps, i) end
        else
            E.start(step.ctx, step.fn, dt)
        end
    end
end
local publish
local function frame(now, dt)
    frames += 1
    local gravity = data[services.Workspace].props.Gravity
    E.pollInput()
    input.frameDelta, input.moved = input.moved, Vector2.zero
    stepControls(dt)
    renderSteps(dt)
    emit(Run, "PreRender", dt)
    emit(Run, "RenderStepped", dt)
    E.wakeSleepers(now)
    emit(Run, "PreAnimation", dt)
    emit(Run, "PreSimulation", dt)
    emit(Run, "Stepped", now, dt)
    for humanoid in table.clone(humanoids) do
        local d = data[humanoid]
        if not d.destroyed and d.parent then stepHumanoid(humanoid, d, dt, gravity) end
    end
    stepParts(dt, gravity)
    stepTouches()
    E.updateTweens(dt)
    for track in table.clone(playingTracks) do
        local d = data[track]
        d.props.TimePosition += dt * (d.speed or 1)
        if d.props.TimePosition >= 1 then
            if d.props.Looped then
                d.props.TimePosition %= 1
                emit(track, "DidLoop")
            else
                d.props.TimePosition = 1
                stopTrack(track, d)
            end
        end
    end
    for sound in E.playingSounds do
        local d = data[sound]
        d.props.TimePosition += dt * d.props.PlaybackSpeed
    end
    stepPrompts()
    emit(Run, "PostSimulation", dt)
    emit(Run, "Heartbeat", dt)
    E.flushDeferred()
    runQueued()
    E.flushDeferred()
    E.flushStore(false)
    if pl.watching() then publish(now) end
end
-- Called about once a millisecond. True while a script task is still waiting on something.
function E.step()
    local now = pl.now()
    if lastFrame == nil then lastFrame = now - 1 / 60 end
    local dt = now - lastFrame
    if dt >= 1 / 60 - 1e-9 then
        lastFrame = now
        frame(now, min(dt, 0.1))
    end
    return E.pendingTasks() > 0 or #startQueue > 0
end

---------------------------------------------------------------- command bar
local commandCtx
function E.command(code)
    commandCtx = commandCtx or E.newContext(nil, "command")
    pl.log("info", "> " .. code)
    local fn = pl.compile("return " .. code, "=Command")
    local err
    if not fn then fn, err = pl.compile(code, "=Command") end
    if not fn then
        pl.log("error", tostring(err))
        return
    end
    setfenv(fn, E.makeEnv(nil))
    E.start(commandCtx, function()
        local results = table.pack(fn())
        if results.n > 0 then pl.log("info", E.join(table.unpack(results, 1, results.n))) end
    end)
    E.flushDeferred()
end

---------------------------------------------------------------- what the page shows
local function show(v)
    local kind = typeOf(v)
    if kind == "Instance" then return E.fullName(v) end
    if kind == "string" then return v end
    if kind == "EnumItem" then return v.Name end
    if kind == "number" then return string.format("%.4g", v) end
    return tostring(v)
end
local light = Vector3.new(0.35, 0.8, 0.45).Unit
local faces = { { 1, 2, 4, 8, 6 }, { -1, 1, 5, 7, 3 }, { 2, 3, 7, 8, 4 }, { -2, 1, 2, 6, 5 }, { 3, 5, 6, 8, 7 }, { -3, 1, 3, 4, 2 } }
local function render(nums, texts)
    local camera = data[services.Workspace].props.CurrentCamera
    if not camera then return end
    local cd = data[camera]
    local cam, cm = cd.props.CFrame, cd.props.CFrame._m
    local f = focal(cd)
    local w2, h2 = input.viewW / 2, input.viewH / 2
    local quads = {}
    for part in parts do
        local d = data[part]
        local p = d.props
        if p.Transparency < 0.98 then
            local m, s = p.CFrame._m, p.Size
            local hx, hy, hz = s.X / 2, s.Y / 2, s.Z / 2
            local px, py, pz = p.CFrame.X - cam.X, p.CFrame.Y - cam.Y, p.CFrame.Z - cam.Z
            -- Corners in camera space.
            local corners = {}
            for i = 0, 7 do
                local lx = if i % 2 == 1 then hx else -hx
                local ly = if floor(i / 2) % 2 == 1 then hy else -hy
                local lz = if i >= 4 then hz else -hz
                local wx, wy, wz = px + m[1] * lx + m[2] * ly + m[3] * lz, py + m[4] * lx + m[5] * ly + m[6] * lz, pz + m[7] * lx + m[8] * ly + m[9] * lz
                corners[i + 1] = { cm[1] * wx + cm[4] * wy + cm[7] * wz, cm[2] * wx + cm[5] * wy + cm[8] * wz, cm[3] * wx + cm[6] * wy + cm[9] * wz }
            end
            for _, face in faces do
                local axis = abs(face[1])
                local sign = if face[1] > 0 then 1 else -1
                local nx, ny, nz = m[axis] * sign, m[axis + 3] * sign, m[axis + 6] * sign
                local half = if axis == 1 then hx elseif axis == 2 then hy else hz
                -- Faces turned away from the camera are not drawn.
                if nx * (px + nx * half) + ny * (py + ny * half) + nz * (pz + nz * half) < 0 then
                    local poly = {}
                    for i = 2, 5 do
                        local a, b = corners[face[i]], corners[face[if i == 5 then 2 else i + 1]]
                        local da, db = -a[3] - 0.1, -b[3] - 0.1
                        if da >= 0 then poly[#poly + 1] = a end
                        if (da >= 0) ~= (db >= 0) then
                            local t = da / (da - db)
                            poly[#poly + 1] = { a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t }
                        end
                    end
                    if #poly >= 3 then
                        local far = 0
                        for _, v in poly do far = max(far, -v[3]) end
                        local shade = 0.5 + 0.5 * max(0, nx * light.X + ny * light.Y + nz * light.Z)
                        quads[#quads + 1] = { far = far, poly = poly, r = p.Color.R * shade, g = p.Color.G * shade, b = p.Color.B * shade, a = 1 - p.Transparency }
                    end
                end
            end
        end
    end
    table.sort(quads, function(a, b) return a.far > b.far end)
    for i = 1, min(#quads, 4000) do
        local q = quads[i]
        local n = #nums
        nums[n + 1], nums[n + 2], nums[n + 3], nums[n + 4], nums[n + 5], nums[n + 6] = 0, #q.poly, q.r, q.g, q.b, q.a
        for _, v in q.poly do
            local scale = f / -v[3]
            nums[#nums + 1] = w2 + v[1] * scale
            nums[#nums + 1] = h2 - v[2] * scale
        end
    end
    local function text(x, y, size, color, alpha, str, align)
        local n = #nums
        texts[#texts + 1] = str
        nums[n + 1], nums[n + 2], nums[n + 3], nums[n + 4], nums[n + 5], nums[n + 6], nums[n + 7], nums[n + 8], nums[n + 9], nums[n + 10] = 1, x, y, size, color.R, color.G, color.B, alpha, #texts - 1, align
    end
    for inst in prompts do
        local d = data[inst]
        local at = d.shown and promptPosition(d)
        if at then
            local x, y, depth = project(cd, at)
            if depth > 0 then text(x, y, 16, Color3.new(1, 1, 1), 1, `[{d.props.KeyboardKeyCode.Name}] {d.props.ActionText}`, 1) end
        end
    end
    for _, o in E.guiObjects() do
        local d = data[o.inst]
        local p = d.props
        if p.BackgroundTransparency < 1 then
            local n = #nums
            local c = p.BackgroundColor3
            nums[n + 1], nums[n + 2], nums[n + 3], nums[n + 4], nums[n + 5], nums[n + 6] = 0, 4, c.R, c.G, c.B, 1 - p.BackgroundTransparency
            for _, v in { o.x, o.y, o.x + o.w, o.y, o.x + o.w, o.y + o.h, o.x, o.y + o.h } do nums[#nums + 1] = v end
        end
        if d.flat.kind.Text == "prop" then
            local str, color = p.Text, p.TextColor3
            if str == "" and d.flat.name == "TextBox" then str, color = p.PlaceholderText, Color3.fromRGB(120, 120, 120) end
            if str ~= "" then
                local align = p.TextXAlignment.Name
                local x = if align == "Left" then o.x + 2 elseif align == "Right" then o.x + o.w - 2 else o.x + o.w / 2
                text(x, o.y + o.h / 2, p.TextSize, color, 1 - p.TextTransparency, str, if align == "Left" then 0 elseif align == "Right" then 2 else 1)
            end
        end
    end
end
publish = function(now)
    if frames % 2 == 0 then
        local nums, texts = {}, {}
        render(nums, texts)
        pl.publish_frame(input.viewW, input.viewH, nums, texts)
    end
    if now - lastPublish < 0.25 then return end
    lastPublish = now
    local lines, count = {}, 0
    local wanted, found = pl.inspect(), nil
    local function walk(inst, depth)
        local d = data[inst]
        count += 1
        if d.id == wanted then found = inst end
        if #lines < 4000 then lines[#lines + 1] = `{depth}\t{d.id}\t{d.flat.name}\t{string.gsub(d.props.Name, "[\t\n]", " ")}` end
        for _, c in d.children do walk(c, depth + 1) end
    end
    for _, c in data[E.game].children do walk(c, 0) end
    local props = {}
    if found then
        local d = data[found]
        local function add(k, v) props[#props + 1] = `{k}\t{string.gsub(show(v), "[\t\n]", " ")}` end
        local keys = {}
        for k, kind in d.flat.kind do
            if kind == "prop" or kind == "getter" then keys[#keys + 1] = k end
        end
        table.sort(keys)
        add("ClassName", d.flat.name)
        add("Parent", if d.parent then d.parent else "nil")
        for _, k in keys do
            if k ~= "ClassName" then
                local ok, v = pcall(function() return found[k] end)
                if ok then add(k, if v == nil then "nil" else v) end
            end
        end
        local attrs = {}
        for k in d.attrs do attrs[#attrs + 1] = k end
        table.sort(attrs)
        for _, k in attrs do add("@" .. k, d.attrs[k]) end
        local tags = found:GetTags()
        if #tags > 0 then add("Tags", table.concat(tags, ", ")) end
    end
    local partCount = 0
    for _ in parts do partCount += 1 end
    local stats = { `Time\t{string.format("%.1f s", now)}`, `Instances\t{count}`, `Parts\t{partCount}`, `Scripts running\t{scriptsRunning}`, `Connections\t{E.connections}`, `Waiting tasks\t{E.pendingTasks()}`, `Memory\t{string.format("%.1f MB", gcinfo() / 1024)}` }
    pl.publish(table.concat(lines, "\n"), table.concat(props, "\n"), table.concat(stats, "\n"))
end

---------------------------------------------------------------- the game itself
E.game = E.create("DataModel", { Name = "Game" })
for _, name in {
    "Workspace", "Players", "Lighting", "ReplicatedFirst", "ReplicatedStorage", "ServerScriptService", "ServerStorage", "StarterGui", "StarterPack", "StarterPlayer", "Teams", "SoundService",
    "TextChatService", "RunService", "UserInputService", "ContextActionService", "TweenService", "HttpService", "DataStoreService", "MemoryStoreService", "TeleportService", "MarketplaceService",
    "CollectionService", "PathfindingService", "PhysicsService", "ProximityPromptService", "Debris", "GuiService", "ContentProvider", "LocalizationService", "TextService", "HapticService",
    "VirtualInputManager", "VirtualUser",
} do
    E.service(name)
end
Run = services.RunService
G.game, G.workspace = E.game, services.Workspace
do
    local ws = services.Workspace
    E.create("Part", { Name = "Baseplate", Size = Vector3.new(512, 20, 512), CFrame = CFrame.new(0, -10, 0), Anchored = true, Color = Color3.fromRGB(91, 154, 76), Material = Enum.Material.Plastic }, ws)
    E.create("SpawnLocation", { Name = "SpawnLocation", Size = Vector3.new(12, 1, 12), CFrame = CFrame.new(0, 0.5, 0), Anchored = true, Color = Color3.fromRGB(163, 162, 165), Duration = 0 }, ws)
    local camera = E.create("Camera", { Name = "Camera" }, ws)
    data[ws].props.CurrentCamera = camera
    E.create("StarterPlayerScripts", nil, services.StarterPlayer)
    E.create("StarterCharacterScripts", nil, services.StarterPlayer)
    local channels = E.create("Folder", { Name = "TextChannels" }, services.TextChatService)
    E.create("TextChannel", { Name = "RBXGeneral" }, channels)
    E.create("TextChannel", { Name = "RBXSystem" }, channels)
end

-- Put the user's scripts where each kind lives, run the server ones, then let the player join.
function E.boot(list)
    local taken = {}
    for _, s in list do
        local home = if s.kind == "Script" then services.ServerScriptService elseif s.kind == "LocalScript" then services.StarterPlayer:FindFirstChildOfClass("StarterPlayerScripts") else services.ReplicatedStorage
        local name = if s.name == "" then s.kind else s.name
        local inst = E.create(s.kind, { Name = name })
        data[inst].source = s.code
        if taken[s.kind .. "/" .. name] then pl.log("warn", `Two {s.kind}s are named "{name}"; scripts that look one up by name will find the first`) end
        taken[s.kind .. "/" .. name] = true
        inst.Parent = home
    end
    runQueued()
    E.flushDeferred()
    addPlayer()
    runQueued()
    E.flushDeferred()
    emit(E.game, "Loaded")
end

---------------------------------------------------------------- what is emulated, as a list
function E.api()
    local out = {}
    local function line(section, key, names)
        table.sort(names)
        out[#out + 1] = `{section}\t{key}\t{table.concat(names, ",")}`
    end
    local function keys(t, skipPrivate)
        local names = {}
        for k in t do
            if type(k) == "string" and not (skipPrivate and string.sub(k, 1, 1) == "_") then names[#names + 1] = k end
        end
        return names
    end
    local globals = keys(G)
    globals[#globals + 1] = "script"
    globals[#globals + 1] = "Enum"
    line("list", "globals", globals)
    local serviceNames, classNames = {}, {}
    for name, spec in classes do
        if spec.service then
            if name ~= "DataModel" then serviceNames[#serviceNames + 1] = name end
        elseif spec.creatable then
            classNames[#classNames + 1] = name
        end
        line("members", name, keys(E.flat(name).kind))
    end
    line("list", "services", serviceNames)
    line("list", "classes", classNames)
    line("list", "extensions", table.clone(E.extensions))
    local typeNames = keys(E.types)
    typeNames[#typeNames + 1] = "Instance"
    line("list", "types", typeNames)
    for name, T in E.types do line("members", name, keys(T, true)) end
    line("members", "Instance", { "new" })
    line("list", "enums", keys(E.enums))
    for name, e in E.enums do
        line("members", "Enum." .. name, keys(e._items))
    end
    for _, lib in { "math", "string", "table", "coroutine", "utf8", "os", "bit32", "buffer", "debug", "task" } do line("members", lib, keys(G[lib])) end
    line("members", "RBXScriptSignal", { "Connect", "Once", "Wait", "ConnectParallel" })
    line("members", "RBXScriptConnection", { "Disconnect", "Connected" })
    return table.concat(out, "\n")
end
