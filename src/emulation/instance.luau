-- Padloom emulation, part 3: Instances. A class table describes every class Padloom emulates
-- (properties with their defaults, methods, events); an Instance is a proxy whose members are
-- checked against its class, so anything Padloom does not emulate fails the way a misspelt
-- member does in Roblox instead of silently doing nothing.
local E = ...
local typeOf, Signal, fire, G, Enum = E.typeof, E.Signal, E.fire, E.globals, E.Enum
local Vector3, Vector2, CFrame, Color3, UDim2, UDim, BrickColor = E.Vector3, E.Vector2, E.CFrame, E.Color3, E.UDim2, E.UDim, E.BrickColor

local data = setmetatable({}, { __mode = "k" }) -- Instance -> its record
local classes = {}
local MT = { __type = "Instance" }
local nextId = 0
E.data, E.classes = data, classes
E.treeHooks = {}    -- f(inst, d): the instance's ancestry changed
E.destroyHooks = {} -- f(inst, d)

---------------------------------------------------------------- classes
-- spec: base, props, refs (Instance valued, nil by default), optional (other nil-able values),
-- getters, setters, hooks (after a change), methods, events, callbacks, creatable, service.
local function class(name, base, spec)
    spec = spec or {}
    spec.name, spec.base = name, base
    for _, key in { "props", "refs", "optional", "getters", "setters", "hooks", "methods", "callbacks" } do spec[key] = spec[key] or {} end
    spec.events = spec.events or {}
    if spec.creatable == nil then spec.creatable = not spec.service and not spec.abstract end
    classes[name] = spec
    return spec
end
E.class = class

local function flat(name)
    local spec = classes[name]
    if spec.flat then return spec.flat end
    local F = { name = name, spec = spec, defaults = {}, refs = {}, optional = {}, getters = {}, setters = {}, hooks = {}, methods = {}, kind = {}, isa = {}, valueChanged = false }
    local chain = {}
    local c = spec
    while c do
        table.insert(chain, 1, c)
        c = if c.base then classes[c.base] else nil
    end
    for _, s in chain do
        F.isa[s.name] = true
        if s.valueChanged then F.valueChanged = true end
        for k, v in s.props do F.defaults[k] = v F.kind[k] = "prop" end
        for k, v in s.refs do F.refs[k] = v F.kind[k] = "prop" end
        for k, v in s.optional do F.optional[k] = v F.kind[k] = "prop" end
        for k, v in s.getters do F.getters[k] = v F.kind[k] = "getter" end
        for k, v in s.setters do F.setters[k] = v end
        for k, v in s.hooks do F.hooks[k] = v end
        for k, v in s.methods do F.methods[k] = v F.kind[k] = "method" end
        for _, k in s.events do F.kind[k] = "event" end
        for k in s.callbacks do F.kind[k] = "callback" end
    end
    spec.flat = F
    return F
end
E.flat = flat

local function isA(inst, className)
    local d = data[inst]
    return d ~= nil and d.flat.isa[className] == true
end
E.isA = isA

local function fullName(inst)
    local parts = {}
    local a = inst
    while a and a ~= E.game do
        table.insert(parts, 1, data[a].props.Name)
        a = data[a].parent
    end
    if #parts == 0 then return data[inst].props.Name end
    return table.concat(parts, ".")
end
E.fullName = fullName

-- Record for a method's self, or the error Roblox gives for a.b() instead of a:b().
local function D(self, method)
    local d = data[self]
    if not d then error(`Expected ':' not '.' calling member function {method}`, 3) end
    return d
end
E.D = D

local function emit(inst, name, ...)
    local s = data[inst].signals[name]
    if s then fire(s, ...) end
end
E.emit = emit

local function notify(inst, d, prop)
    local s = d.signals.Changed
    if s then
        if d.flat.valueChanged then
            if prop == "Value" then fire(s, d.props.Value) end
        else
            fire(s, prop)
        end
    end
    local ps = d.propSignals[prop]
    if ps then fire(ps) end
end
E.notify = notify

---------------------------------------------------------------- tree
local function descendants(inst, out)
    out = out or {}
    for _, c in data[inst].children do
        out[#out + 1] = c
        descendants(c, out)
    end
    return out
end
E.descendants = descendants

local function fireUp(start, event, inst)
    local list
    local a = start
    while a do
        local s = data[a].signals[event]
        if s and E.listening(s) then
            if not list then
                list = descendants(inst)
                table.insert(list, 1, inst)
            end
            for _, x in list do fire(s, x) end
        end
        a = data[a].parent
    end
end

local function setParent(inst, d, parent, force)
    if d.parent == parent then return end
    if d.locked and not force then
        error(`The Parent property of {d.props.Name} is locked, current parent: NULL, new parent {if parent then tostring(parent) else "NULL"}`, 3)
    end
    if parent ~= nil then
        if typeOf(parent) ~= "Instance" then error(`Unable to assign property Parent. Instance expected, got {typeOf(parent)}`, 3) end
        if parent == inst then error(`Attempt to set {d.props.Name} as its own parent`, 3) end
        local a = parent
        while a do
            if a == inst then error(`Attempt to set parent of {fullName(inst)} to {fullName(parent)} would result in circular reference`, 3) end
            a = data[a].parent
        end
        if d.flat.spec.service and not force then error(`Cannot change Parent of type {d.flat.name}`, 3) end
    end
    local old = d.parent
    if old then
        fireUp(old, "DescendantRemoving", inst)
        local od = data[old]
        local i = table.find(od.children, inst)
        if i then table.remove(od.children, i) end
    end
    d.parent = parent
    if parent then table.insert(data[parent].children, inst) end
    local affected = descendants(inst)
    table.insert(affected, 1, inst)
    for _, x in affected do
        local xd = data[x]
        for _, hook in E.treeHooks do hook(x, xd) end
    end
    if old then emit(old, "ChildRemoved", inst) end
    notify(inst, d, "Parent")
    for _, x in affected do emit(x, "AncestryChanged", inst, parent) end
    if parent then
        local pd = data[parent]
        emit(parent, "ChildAdded", inst)
        local waiting = pd.childWaiters and pd.childWaiters[d.props.Name]
        if waiting then
            pd.childWaiters[d.props.Name] = nil
            for _, w in waiting do w(inst) end
        end
        fireUp(parent, "DescendantAdded", inst)
    end
end
E.setParent = setParent

local function new(className, parent)
    local F = flat(className)
    nextId += 1
    local inst = setmetatable({}, MT)
    local props = table.clone(F.defaults)
    props.Name = props.Name or className
    data[inst] = { id = nextId, flat = F, props = props, children = {}, parent = nil, signals = {}, propSignals = {}, attrs = {}, attrSignals = {}, tags = {}, callbacks = {}, destroyed = false, locked = false }
    if F.spec.init then
        local c = F.spec
        local inits = {}
        while c do
            if c.init then table.insert(inits, 1, c.init) end
            c = if c.base then classes[c.base] else nil
        end
        for _, init in inits do init(inst, data[inst]) end
    end
    if parent then setParent(inst, data[inst], parent) end
    return inst
end
-- Internal constructor: any class, with properties set straight away.
function E.create(className, props, parent)
    local inst = new(className)
    if props then
        for k, v in props do inst[k] = v end
    end
    if parent then inst.Parent = parent end
    return inst
end

local function destroy(inst)
    local d = data[inst]
    if d.destroyed then return end
    emit(inst, "Destroying")
    d.destroyed = true
    setParent(inst, d, nil, true)
    d.locked = true
    for _, child in table.clone(d.children) do destroy(child) end
    for _, hook in E.destroyHooks do hook(inst, d) end
    for _, group in { d.signals, d.propSignals, d.attrSignals } do
        for _, s in group do E.closeSignal(s) end
    end
end
E.destroy = destroy

---------------------------------------------------------------- member access
local function coerce(F, k, v)
    local default = F.defaults[k]
    if default ~= nil then
        local want, got = typeOf(default), typeOf(v)
        if want == "EnumItem" then
            local item = E.toEnum(default.EnumType, v)
            if not item then error(`Unable to assign property {k}. EnumItem of type {default.EnumType._name} expected, got {got}`, 3) end
            return item
        end
        if want == got then return v end
        if want == "string" and got == "number" then return tostring(v) end
        if want == "number" and got == "string" and tonumber(v) then return tonumber(v) end
        error(`Unable to assign property {k}. {want} expected, got {got}`, 3)
    end
    local ref = F.refs[k]
    if ref then
        if v ~= nil and not isA(v, ref) then error(`Unable to assign property {k}. {ref} expected, got {if typeOf(v) == "Instance" then data[v].flat.name else typeOf(v)}`, 3) end
        return v
    end
    local kind = F.optional[k]
    if v ~= nil and kind ~= "any" and typeOf(v) ~= kind then error(`Unable to assign property {k}. {kind} expected, got {typeOf(v)}`, 3) end
    return v
end

function MT.__index(inst, k)
    local d = data[inst]
    local F = d.flat
    local kind = F.kind[k]
    if kind == "prop" then
        return d.props[k]
    elseif kind == "method" then
        return F.methods[k]
    elseif kind == "getter" then
        return F.getters[k](inst, d)
    elseif kind == "event" then
        local s = d.signals[k]
        if not s then
            s = Signal.new(k)
            d.signals[k] = s
        end
        return s
    elseif kind == "callback" then
        error(`{k} is a callback member of {F.name}; you can only set the callback value, get is not available`, 2)
    end
    if k == "Parent" then return d.parent end
    for _, c in d.children do
        if data[c].props.Name == k then return c end
    end
    error(`{tostring(k)} is not a valid member of {F.name} "{fullName(inst)}"`, 2)
end

function MT.__newindex(inst, k, v)
    local d = data[inst]
    local F = d.flat
    local kind = F.kind[k]
    if k == "Parent" then
        setParent(inst, d, v)
    elseif F.setters[k] then
        F.setters[k](inst, d, v)
    elseif kind == "prop" then
        v = coerce(F, k, v)
        local old = d.props[k]
        if old == v then return end
        d.props[k] = v
        local hook = F.hooks[k]
        if hook then hook(inst, d, v, old) end
        notify(inst, d, k)
    elseif kind == "getter" then
        error(`Unable to assign property {k}. Property is read only`, 2)
    elseif kind == "callback" then
        if v ~= nil and type(v) ~= "function" then error(`Unable to assign callback {k}. function expected, got {typeOf(v)}`, 2) end
        d.callbacks[k] = v
        if v ~= nil then d.callbackCtx = E.current end
    else
        error(`{tostring(k)} is not a valid member of {F.name} "{fullName(inst)}"`, 2)
    end
end
function MT.__tostring(inst) return data[inst].props.Name end
E.coerce = coerce
-- Store a property from inside the library: no checks, but listeners still hear about it.
function E.set(inst, k, v)
    local d = data[inst]
    if d.props[k] == v then return end
    d.props[k] = v
    notify(inst, d, k)
end

---------------------------------------------------------------- Instance
local attributeTypes = { string = true, boolean = true, number = true, UDim = true, UDim2 = true, BrickColor = true, Color3 = true, Vector2 = true, Vector3 = true, CFrame = true, NumberSequence = true, ColorSequence = true, NumberRange = true, Rect = true, Font = true }

local I = class("Instance", nil, {
    abstract = true,
    props = { Name = false, Archivable = true },
    events = { "Changed", "ChildAdded", "ChildRemoved", "DescendantAdded", "DescendantRemoving", "AncestryChanged", "Destroying", "AttributeChanged" },
})
I.props.Name = nil
function I.getters.ClassName(_, d) return d.flat.name end
function I.getters.Name(_, d) return d.props.Name end
function I.setters.Name(inst, d, v)
    if type(v) == "number" then v = tostring(v) end
    if type(v) ~= "string" then error(`Unable to assign property Name. string expected, got {typeOf(v)}`, 3) end
    if d.props.Name == v then return end
    d.props.Name = v
    notify(inst, d, "Name")
    -- A WaitForChild on the parent may be waiting for this name.
    local pd = d.parent and data[d.parent]
    local waiting = pd and pd.childWaiters and pd.childWaiters[v]
    if waiting then
        pd.childWaiters[v] = nil
        for _, w in waiting do w(inst) end
    end
end
local M = I.methods
function M:GetChildren() return table.clone(D(self, "GetChildren").children) end
function M:GetDescendants() D(self, "GetDescendants") return descendants(self) end
function M:FindFirstChild(name, recursive)
    local d = D(self, "FindFirstChild")
    name = tostring(name)
    for _, c in d.children do
        if data[c].props.Name == name then return c end
    end
    if recursive then
        for _, c in descendants(self) do
            if data[c].props.Name == name then return c end
        end
    end
    return nil
end
function M:FindFirstChildOfClass(className)
    for _, c in D(self, "FindFirstChildOfClass").children do
        if data[c].flat.name == className then return c end
    end
    return nil
end
function M:FindFirstChildWhichIsA(className, recursive)
    local d = D(self, "FindFirstChildWhichIsA")
    for _, c in if recursive then descendants(self) else d.children do
        if data[c].flat.isa[className] then return c end
    end
    return nil
end
function M:FindFirstDescendant(name)
    D(self, "FindFirstDescendant")
    for _, c in descendants(self) do
        if data[c].props.Name == name then return c end
    end
    return nil
end
local function ancestor(self, method, test)
    local a = D(self, method).parent
    while a do
        if test(data[a]) then return a end
        a = data[a].parent
    end
    return nil
end
function M:FindFirstAncestor(name) return ancestor(self, "FindFirstAncestor", function(d) return d.props.Name == name end) end
function M:FindFirstAncestorOfClass(className) return ancestor(self, "FindFirstAncestorOfClass", function(d) return d.flat.name == className end) end
function M:FindFirstAncestorWhichIsA(className) return ancestor(self, "FindFirstAncestorWhichIsA", function(d) return d.flat.isa[className] == true end) end
function M:WaitForChild(name, timeout)
    local d = D(self, "WaitForChild")
    if type(name) ~= "string" then error(`WaitForChild: string expected, got {typeOf(name)}`, 2) end
    for _, c in d.children do
        if data[c].props.Name == name then return c end
    end
    local path = fullName(self)
    return E.yield(function(co)
        local done = false
        d.childWaiters = d.childWaiters or {}
        local list = d.childWaiters[name] or {}
        d.childWaiters[name] = list
        local function finish(child)
            if done then return end
            done = true
            E.resume(co, child)
        end
        table.insert(list, finish)
        if timeout ~= nil then
            E.task.delay(tonumber(timeout) or 0, function()
                local i = table.find(list, finish)
                if i then table.remove(list, i) end
                finish(nil)
            end)
        else
            E.task.delay(5, function()
                if not done then E.pl.log("warn", `Infinite yield possible on '{path}:WaitForChild("{name}")'`) end
            end)
        end
    end)
end
function M:IsA(className)
    local d = D(self, "IsA")
    return d.flat.isa[className] == true
end
function M:IsDescendantOf(other)
    local a = D(self, "IsDescendantOf").parent
    while a do
        if a == other then return true end
        a = data[a].parent
    end
    return false
end
function M:IsAncestorOf(other)
    D(self, "IsAncestorOf")
    if typeOf(other) ~= "Instance" then return false end
    return other:IsDescendantOf(self)
end
function M:Destroy() D(self, "Destroy") destroy(self) end
function M:ClearAllChildren()
    for _, c in table.clone(D(self, "ClearAllChildren").children) do destroy(c) end
end
function M:GetFullName() D(self, "GetFullName") return fullName(self) end
function M:GetAttribute(name) return D(self, "GetAttribute").attrs[name] end
function M:GetAttributes() return table.clone(D(self, "GetAttributes").attrs) end
function M:SetAttribute(name, value)
    local d = D(self, "SetAttribute")
    if type(name) ~= "string" or name == "" then error("SetAttribute: the attribute name must be a non-empty string", 2) end
    if #name > 100 or string.find(name, "[^%w_]") then error(`SetAttribute: "{name}" is not a valid attribute name (letters, digits and underscore only, up to 100 characters)`, 2) end
    if string.sub(name, 1, 3) == "RBX" then error("SetAttribute: names starting with RBX are reserved", 2) end
    if value ~= nil and not attributeTypes[typeOf(value)] then error(`SetAttribute: {typeOf(value)} is not a supported attribute type`, 2) end
    if d.attrs[name] == value then return end
    d.attrs[name] = value
    emit(self, "AttributeChanged", name)
    local s = d.attrSignals[name]
    if s then fire(s) end
end
function M:GetPropertyChangedSignal(prop)
    local d = D(self, "GetPropertyChangedSignal")
    local kind = d.flat.kind[prop]
    if prop ~= "Parent" and kind ~= "prop" and kind ~= "getter" then error(`{tostring(prop)} is not a valid property name.`, 2) end
    local s = d.propSignals[prop]
    if not s then
        s = Signal.new(prop .. "Changed")
        d.propSignals[prop] = s
    end
    return s
end
function M:GetAttributeChangedSignal(name)
    local d = D(self, "GetAttributeChangedSignal")
    local s = d.attrSignals[name]
    if not s then
        s = Signal.new(tostring(name) .. "AttributeChanged")
        d.attrSignals[name] = s
    end
    return s
end
-- Tags, shared with CollectionService.
E.tagged = {}        -- tag -> { [inst] = true }
E.tagSignals = {}    -- tag -> { added = Signal, removed = Signal }
local function inGame(inst)
    local a = inst
    while a do
        if a == E.game then return true end
        a = data[a].parent
    end
    return false
end
E.inGame = inGame
function M:AddTag(tag)
    local d = D(self, "AddTag")
    if type(tag) ~= "string" then error("AddTag: string expected", 2) end
    if d.tags[tag] then return end
    d.tags[tag] = true
    if inGame(self) then
        E.tagged[tag] = E.tagged[tag] or {}
        E.tagged[tag][self] = true
        local s = E.tagSignals[tag]
        if s then fire(s.added, self) end
    end
end
function M:RemoveTag(tag)
    local d = D(self, "RemoveTag")
    if not d.tags[tag] then return end
    d.tags[tag] = nil
    if E.tagged[tag] and E.tagged[tag][self] then
        E.tagged[tag][self] = nil
        local s = E.tagSignals[tag]
        if s then fire(s.removed, self) end
    end
end
function M:HasTag(tag) return D(self, "HasTag").tags[tag] == true end
function M:GetTags()
    local out = {}
    for tag in D(self, "GetTags").tags do out[#out + 1] = tag end
    table.sort(out)
    return out
end
-- Tagged instances count only while they are in the game tree.
table.insert(E.treeHooks, function(inst, d)
    if next(d.tags) == nil then return end
    local inside = inGame(inst)
    for tag in d.tags do
        local set = E.tagged[tag] or {}
        E.tagged[tag] = set
        if inside and not set[inst] then
            set[inst] = true
            if E.tagSignals[tag] then fire(E.tagSignals[tag].added, inst) end
        elseif not inside and set[inst] then
            set[inst] = nil
            if E.tagSignals[tag] then fire(E.tagSignals[tag].removed, inst) end
        end
    end
end)

function M:Clone()
    D(self, "Clone")
    local map = {}
    local function copy(inst)
        local d = data[inst]
        if not d.props.Archivable then return nil end
        if not d.flat.spec.creatable and not d.flat.spec.cloneable then error(`{d.flat.name} cannot be cloned`, 3) end
        local c = new(d.flat.name)
        local cd = data[c]
        cd.props = table.clone(d.props)
        cd.attrs = table.clone(d.attrs)
        cd.source, cd.sourceName = d.source, d.sourceName
        map[inst] = c
        for _, child in d.children do
            local cc = copy(child)
            if cc then
                data[cc].parent = c
                table.insert(cd.children, cc)
            end
        end
        return c
    end
    local root = copy(self)
    if not root then return nil end
    -- References into the copied tree point at the copies.
    for original, c in map do
        local cd = data[c]
        for k in cd.flat.refs do
            local target = cd.props[k]
            if target and map[target] then cd.props[k] = map[target] end
        end
        for tag in data[original].tags do cd.tags[tag] = true end
        if cd.flat.spec.cloned then cd.flat.spec.cloned(c, cd, original, data[original]) end
    end
    return root
end

G.Instance = table.freeze({
    new = function(className, parent)
        if type(className) ~= "string" then error(`Instance.new: string expected, got {typeOf(className)}`, 2) end
        local spec = classes[className]
        if not spec or not spec.creatable then
            error(`Unable to create an Instance of type "{className}"{if spec then "" else " (Padloom does not emulate this class)"}`, 2)
        end
        if parent ~= nil and typeOf(parent) ~= "Instance" then error(`Instance.new: Instance expected for the parent, got {typeOf(parent)}`, 2) end
        return new(className, parent)
    end,
})

---------------------------------------------------------------- plain classes
class("Folder", "Instance")
class("Configuration", "Instance")
class("Actor", "Model")
for name, default in { StringValue = "", IntValue = 0, NumberValue = 0, BoolValue = false, Vector3Value = Vector3.zero, CFrameValue = CFrame.identity, Color3Value = Color3.new(), BrickColorValue = BrickColor.new("Medium stone grey") } do
    class(name, "ValueBase", { props = { Value = default } })
end
class("ValueBase", "Instance", { abstract = true, valueChanged = true })
class("ObjectValue", "ValueBase", { refs = { Value = "Instance" } })
classes.IntValue.setters.Value = function(inst, d, v)
    if type(v) ~= "number" then error(`Unable to assign property Value. number expected, got {typeOf(v)}`, 3) end
    v = if v >= 0 then math.floor(v) else math.ceil(v)
    if d.props.Value ~= v then
        d.props.Value = v
        notify(inst, d, "Value")
    end
end

---------------------------------------------------------------- parts and models
local function degrees(x, y, z) return Vector3.new(math.deg(x), math.deg(y), math.deg(z)) end
local function setCFrame(inst, d, value)
    if d.props.CFrame == value then return end
    d.props.CFrame = value
    d.moved = true
    d.resting = false
    notify(inst, d, "CFrame")
    for _, k in { "Position", "Orientation", "Rotation" } do
        local s = d.propSignals[k]
        if s then fire(s) end
    end
end
E.setCFrame = setCFrame

class("PVInstance", "Instance", { abstract = true })
local Part = class("BasePart", "PVInstance", {
    abstract = true,
    props = {
        CFrame = CFrame.identity, Size = Vector3.new(4, 1, 2), Anchored = false, Transparency = 0, Reflectance = 0, CanCollide = true, CanTouch = true, CanQuery = true,
        Material = Enum.Material.Plastic, Color = Color3.fromRGB(163, 162, 165), AssemblyLinearVelocity = Vector3.zero, AssemblyAngularVelocity = Vector3.zero,
        Massless = false, CollisionGroup = "Default", CastShadow = true, Locked = false, PivotOffset = CFrame.identity,
    },
    optional = { CustomPhysicalProperties = "PhysicalProperties" },
    events = { "Touched", "TouchEnded" },
})
function Part.getters.Position(_, d) return d.props.CFrame.Position end
function Part.getters.Orientation(_, d) return degrees(d.props.CFrame:ToOrientation()) end
function Part.getters.Rotation(_, d) return degrees(d.props.CFrame:ToEulerAnglesXYZ()) end
function Part.getters.BrickColor(_, d) return BrickColor.new(d.props.Color) end
function Part.getters.Mass(inst, d) return inst:GetMass() end
function Part.getters.AssemblyMass(inst) return inst:GetMass() end
function Part.getters.Velocity(_, d) return d.props.AssemblyLinearVelocity end
function Part.setters.CFrame(inst, d, v)
    if typeOf(v) ~= "CFrame" then error(`Unable to assign property CFrame. CFrame expected, got {typeOf(v)}`, 3) end
    setCFrame(inst, d, v)
end
function Part.setters.Position(inst, d, v)
    if typeOf(v) ~= "Vector3" then error(`Unable to assign property Position. Vector3 expected, got {typeOf(v)}`, 3) end
    setCFrame(inst, d, d.props.CFrame.Rotation + v)
end
function Part.setters.Orientation(inst, d, v)
    if typeOf(v) ~= "Vector3" then error(`Unable to assign property Orientation. Vector3 expected, got {typeOf(v)}`, 3) end
    setCFrame(inst, d, CFrame.fromOrientation(math.rad(v.X), math.rad(v.Y), math.rad(v.Z)) + d.props.CFrame.Position)
end
function Part.setters.Rotation(inst, d, v)
    if typeOf(v) ~= "Vector3" then error(`Unable to assign property Rotation. Vector3 expected, got {typeOf(v)}`, 3) end
    setCFrame(inst, d, CFrame.Angles(math.rad(v.X), math.rad(v.Y), math.rad(v.Z)) + d.props.CFrame.Position)
end
function Part.setters.BrickColor(inst, d, v)
    if typeOf(v) ~= "BrickColor" then error(`Unable to assign property BrickColor. BrickColor expected, got {typeOf(v)}`, 3) end
    inst.Color = v.Color
end
function Part.setters.Velocity(inst, _, v) inst.AssemblyLinearVelocity = v end
function Part.setters.Size(inst, d, v)
    if typeOf(v) ~= "Vector3" then error(`Unable to assign property Size. Vector3 expected, got {typeOf(v)}`, 3) end
    v = Vector3.new(math.max(v.X, 0.001), math.max(v.Y, 0.001), math.max(v.Z, 0.001))
    if d.props.Size == v then return end
    d.props.Size = v
    d.moved, d.resting = true, false
    notify(inst, d, "Size")
end
for _, k in { "Anchored", "CanCollide", "AssemblyLinearVelocity", "AssemblyAngularVelocity" } do
    Part.hooks[k] = function(_, d) d.resting = false end
end
function Part.methods:GetMass()
    local d = D(self, "GetMass")
    if d.props.Massless then return 0 end
    local density = if d.props.CustomPhysicalProperties then d.props.CustomPhysicalProperties.Density else (E.materialPhysics[d.props.Material.Name] or E.materialPhysics.Plastic)[1]
    local s = d.props.Size
    return s.X * s.Y * s.Z * density
end
function Part.methods:GetPivot() local d = D(self, "GetPivot") return d.props.CFrame * d.props.PivotOffset end
function Part.methods:PivotTo(target)
    local d = D(self, "PivotTo")
    if typeOf(target) ~= "CFrame" then error(`PivotTo: CFrame expected, got {typeOf(target)}`, 2) end
    setCFrame(self, d, target * d.props.PivotOffset:Inverse())
end
function Part.methods:ApplyImpulse(impulse)
    local d = D(self, "ApplyImpulse")
    if typeOf(impulse) ~= "Vector3" then error(`ApplyImpulse: Vector3 expected, got {typeOf(impulse)}`, 2) end
    local mass = self:GetMass()
    if d.props.Anchored or mass <= 0 then return end
    self.AssemblyLinearVelocity = d.props.AssemblyLinearVelocity + impulse / mass
end
class("Part", "BasePart", { props = { Shape = Enum.PartType.Block } })
class("MeshPart", "BasePart", { props = { MeshId = "", TextureID = "" } })
class("WedgePart", "BasePart")
class("CornerWedgePart", "BasePart")
class("TrussPart", "BasePart")
class("Seat", "Part", { props = { Disabled = false }, refs = { Occupant = "Humanoid" } })
class("SpawnLocation", "Part", { props = { Enabled = true, Neutral = true, Duration = 10, AllowTeamChangeOnTouch = false, TeamColor = BrickColor.new("Medium stone grey") } })

-- Every BasePart under a model, and the box around them.
local function modelParts(inst)
    local parts = {}
    for _, c in descendants(inst) do
        if data[c].flat.isa.BasePart then parts[#parts + 1] = c end
    end
    return parts
end
E.modelParts = modelParts
local Model = class("Model", "PVInstance", { refs = { PrimaryPart = "BasePart" }, optional = { WorldPivot = "CFrame" } })
local function modelBounds(inst)
    local parts = modelParts(inst)
    if #parts == 0 then return CFrame.identity, Vector3.zero end
    local min, max
    for _, p in parts do
        local pd = data[p]
        local lo, hi = E.aabb(pd.props.CFrame, pd.props.Size)
        min = if min then min:Min(lo) else lo
        max = if max then max:Max(hi) else hi
    end
    return CFrame.new((min + max) / 2), max - min
end
function Model.methods:GetPivot()
    local d = D(self, "GetPivot")
    local primary = d.props.PrimaryPart
    if primary then return primary:GetPivot() end
    if d.props.WorldPivot then return d.props.WorldPivot end
    return (modelBounds(self))
end
function Model.methods:PivotTo(target)
    D(self, "PivotTo")
    if typeOf(target) ~= "CFrame" then error(`PivotTo: CFrame expected, got {typeOf(target)}`, 2) end
    local delta = target * self:GetPivot():Inverse()
    for _, p in modelParts(self) do setCFrame(p, data[p], delta * data[p].props.CFrame) end
    local d = data[self]
    if d.props.WorldPivot then d.props.WorldPivot = delta * d.props.WorldPivot end
end
function Model.methods:MoveTo(position)
    D(self, "MoveTo")
    if typeOf(position) ~= "Vector3" then error(`MoveTo: Vector3 expected, got {typeOf(position)}`, 2) end
    local pivot = self:GetPivot()
    self:PivotTo(pivot.Rotation + position)
end
function Model.methods:GetBoundingBox() D(self, "GetBoundingBox") return modelBounds(self) end
function Model.methods:GetExtentsSize() D(self, "GetExtentsSize") return (select(2, modelBounds(self))) end
function Model.methods:SetPrimaryPartCFrame(target)
    local d = D(self, "SetPrimaryPartCFrame")
    if not d.props.PrimaryPart then error("Model:SetPrimaryPartCFrame() failed because no PrimaryPart has been set, or the PrimaryPart no longer exists. Please set Model.PrimaryPart before using this.", 2) end
    self:PivotTo(target)
end
function Model.methods:GetPrimaryPartCFrame()
    local d = D(self, "GetPrimaryPartCFrame")
    if not d.props.PrimaryPart then error("Model:GetPrimaryPartCFrame() failed because no PrimaryPart has been set, or the PrimaryPart no longer exists. Please set Model.PrimaryPart before using this.", 2) end
    return d.props.PrimaryPart.CFrame
end

class("Attachment", "Instance", { props = { CFrame = CFrame.identity, Visible = false } })
classes.Attachment.getters.Position = function(_, d) return d.props.CFrame.Position end
classes.Attachment.setters.Position = function(inst, d, v)
    if typeOf(v) ~= "Vector3" then error(`Unable to assign property Position. Vector3 expected, got {typeOf(v)}`, 3) end
    inst.CFrame = d.props.CFrame.Rotation + v
end
classes.Attachment.getters.WorldCFrame = function(_, d)
    local parent = d.parent
    return if parent and data[parent].flat.isa.BasePart then data[parent].props.CFrame * d.props.CFrame else d.props.CFrame
end
classes.Attachment.getters.WorldPosition = function(inst) return inst.WorldCFrame.Position end
class("WeldConstraint", "Instance", { props = { Enabled = true }, refs = { Part0 = "BasePart", Part1 = "BasePart" } })
class("ForceField", "Instance", { props = { Visible = true } })

---------------------------------------------------------------- scripts
class("LuaSourceContainer", "Instance", { abstract = true })
local BaseScript = class("BaseScript", "LuaSourceContainer", { abstract = true, props = { Enabled = true, RunContext = Enum.RunContext.Legacy } })
function BaseScript.getters.Disabled(_, d) return not d.props.Enabled end
function BaseScript.setters.Disabled(inst, _, v)
    if type(v) ~= "boolean" then error(`Unable to assign property Disabled. boolean expected, got {typeOf(v)}`, 3) end
    inst.Enabled = not v
end
class("Script", "BaseScript")
class("LocalScript", "BaseScript")
class("ModuleScript", "LuaSourceContainer")

---------------------------------------------------------------- communication
class("BindableEvent", "Instance", { events = { "Event" } })
classes.BindableEvent.methods.Fire = function(self, ...)
    D(self, "Fire")
    emit(self, "Event", ...)
end
class("BindableFunction", "Instance", { callbacks = { OnInvoke = true } })
classes.BindableFunction.methods.Invoke = function(self, ...)
    local d = D(self, "Invoke")
    while not d.callbacks.OnInvoke do
        -- As in Roblox, Invoke waits until a callback has been set.
        E.task.wait()
        if d.destroyed then error("BindableFunction was destroyed while Invoke was waiting for OnInvoke", 2) end
    end
    return d.callbacks.OnInvoke(...)
end
