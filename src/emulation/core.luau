-- Padloom emulation, part 1: the task scheduler, signals, error reporting and the global
-- environment every emulated script sees. Everything hangs off the shared table E.
local E = ...
local pl = E.pl
local STOPPED = "padloom: script stopped"
E.STOPPED = STOPPED

---------------------------------------------------------------- typeof
local nativeTypeof = typeof
local function typeOf(v)
    local t = nativeTypeof(v)
    if t == "table" then
        local mt = getmetatable(v)
        if type(mt) == "table" then
            local name = rawget(mt, "__type")
            if name then return name end
        end
    end
    return t
end
E.typeof = typeOf

-- A metatable for a named kind of object (Vector3, RBXScriptSignal ...).
function E.typed(name)
    local mt = { __type = name }
    mt.__index = mt
    return mt
end

-- "a Vector3" style argument checking for the library itself.
function E.expect(value, kind, what, level)
    local got = typeOf(value)
    if got ~= kind then error(`{what}: {kind} expected, got {got}`, (level or 2) + 1) end
    return value
end

---------------------------------------------------------------- logging
local function join(...)
    local n = select("#", ...)
    local t = table.create(n)
    for i = 1, n do t[i] = tostring((select(i, ...))) end
    return table.concat(t, " ")
end
E.join = join

local function trace(co)
    local out = {}
    for line in string.gmatch(debug.traceback(co), "[^\n]+") do
        if not (string.find(line, "^padloom/") or string.find(line, "^%[C%]") or line == "") then
            out[#out + 1] = "  at " .. line
        end
    end
    return out
end

function E.reportError(err, co)
    local msg = tostring(err)
    msg = string.gsub(msg, "^runtime error: ", "")
    local lines = co and trace(co) or {}
    table.insert(lines, 1, msg)
    pl.log("error", table.concat(lines, "\n"))
end

---------------------------------------------------------------- scheduler
-- Each thread belongs to the script that started it. The context says which script and which
-- side (server or client), and stopping a script stops everything in its context.
local threadCtx = setmetatable({}, { __mode = "k" })
E.current = nil
local sleeping = {} -- { co, wake, since | args }
local deferred = {} -- { co, args }
local waiters = 0   -- threads parked in Signal:Wait() or another yielding call

function E.newContext(script, side)
    return { script = script, side = side, conns = {}, dead = false }
end

function E.killContext(ctx)
    if ctx.dead then return end
    ctx.dead = true
    for conn in ctx.conns do conn:Disconnect() end
    table.clear(ctx.conns)
end

local function go(co, ...)
    if coroutine.status(co) ~= "suspended" then return end
    local ctx = threadCtx[co]
    if ctx and ctx.dead then
        coroutine.close(co)
        return
    end
    local prev = E.current
    E.current = ctx or prev
    pl.mark()
    local ok, err = coroutine.resume(co, ...)
    E.current = prev
    if not ok then
        if string.find(tostring(err), STOPPED, 1, true) then error(STOPPED, 0) end
        E.reportError(err, co)
    end
end
E.go = go

local function thread(f, what)
    if type(f) == "thread" then return f end
    if type(f) ~= "function" then error(`{what}: function or thread expected, got {typeOf(f)}`, 3) end
    local co = coroutine.create(f)
    threadCtx[co] = E.current
    return co
end

-- Start a function as its own task in a given context (used for event handlers and scripts).
function E.start(ctx, f, ...)
    local co = coroutine.create(f)
    threadCtx[co] = ctx
    go(co, ...)
    return co
end

-- Park the running thread: `register` gets the thread, and E.resume(thread, ...) wakes it.
function E.yield(register)
    if not coroutine.isyieldable() then error("This function can only be called from a script task", 3) end
    local co = coroutine.running()
    waiters += 1
    register(co)
    return coroutine.yield()
end
function E.resume(co, ...)
    waiters -= 1
    go(co, ...)
end

local task = {}
function task.spawn(f, ...)
    local co = thread(f, "task.spawn")
    go(co, ...)
    return co
end
function task.defer(f, ...)
    local co = thread(f, "task.defer")
    deferred[#deferred + 1] = { co = co, args = table.pack(...) }
    return co
end
function task.delay(seconds, f, ...)
    local co = thread(f, "task.delay")
    sleeping[#sleeping + 1] = { co = co, wake = pl.now() + (tonumber(seconds) or 0), args = table.pack(...) }
    return co
end
function task.wait(seconds)
    if not coroutine.isyieldable() then error("task.wait can only be called from a script task", 2) end
    local since = pl.now()
    sleeping[#sleeping + 1] = { co = coroutine.running(), wake = since + (tonumber(seconds) or 0), since = since }
    return coroutine.yield()
end
function task.cancel(co)
    if type(co) ~= "thread" then error(`task.cancel: thread expected, got {typeOf(co)}`, 2) end
    for i = #sleeping, 1, -1 do
        if sleeping[i].co == co then table.remove(sleeping, i) end
    end
    for i = #deferred, 1, -1 do
        if deferred[i].co == co then table.remove(deferred, i) end
    end
    local status = coroutine.status(co)
    if status == "suspended" then
        coroutine.close(co)
    elseif status ~= "dead" then
        error("task.cancel: cannot cancel a thread that is running", 2)
    end
end
-- Emulated scripts all run serially on one thread, so there is no parallel phase to enter or
-- leave: both calls return straight away with the script still running serially.
function task.synchronize() end
function task.desynchronize() end
E.task = table.freeze(task)

-- Run everything that asked to be deferred, including what those tasks defer in turn.
function E.flushDeferred()
    local guard = 0
    while #deferred > 0 do
        local batch = deferred
        deferred = {}
        for _, d in batch do go(d.co, table.unpack(d.args, 1, d.args.n)) end
        guard += 1
        if guard > 80 then
            pl.log("error", "task.defer: more than 80 rounds of deferred tasks in one step; the rest wait for the next step")
            break
        end
    end
end

-- Wake every sleeper whose time has come. Called once a frame.
function E.wakeSleepers(now)
    if #sleeping == 0 then return end
    local due, keep = {}, {}
    for _, s in sleeping do
        if s.wake <= now then due[#due + 1] = s else keep[#keep + 1] = s end
    end
    sleeping = keep
    for _, s in due do
        if s.since then go(s.co, now - s.since) else go(s.co, table.unpack(s.args, 1, s.args.n)) end
    end
end

-- Could a script task still run without new input? (Used to end test sessions.)
function E.pendingTasks()
    return #sleeping + #deferred + waiters
end

---------------------------------------------------------------- signals
local Signal = E.typed("RBXScriptSignal")
local Connection = E.typed("RBXScriptConnection")
E.connections = 0

function Connection:Disconnect()
    if not self.Connected then return end
    self.Connected = false
    E.connections -= 1
    local list = self._signal._list
    local i = table.find(list, self)
    if i then table.remove(list, i) end
    if self._ctx then self._ctx.conns[self] = nil end
end
Connection.disconnect = Connection.Disconnect
function Connection:__tostring() return "Connection" end

function Signal.new(name)
    return setmetatable({ _list = {}, _waiting = {}, _name = name or "Signal" }, Signal)
end
function Signal:Connect(fn)
    if type(fn) ~= "function" then error("Attempt to connect failed: Passed value is not a function", 2) end
    local conn = setmetatable({ Connected = true, _signal = self, _fn = fn, _ctx = E.current }, Connection)
    table.insert(self._list, conn)
    E.connections += 1
    if E.current then E.current.conns[conn] = true end
    if self._onConnect then self._onConnect(self) end
    return conn
end
function Signal:Once(fn)
    if type(fn) ~= "function" then error("Attempt to connect failed: Passed value is not a function", 2) end
    local conn
    conn = self:Connect(function(...)
        conn:Disconnect()
        return fn(...)
    end)
    return conn
end
function Signal:Wait()
    return E.yield(function(co) table.insert(self._waiting, co) end)
end
Signal.connect, Signal.wait, Signal.ConnectParallel = Signal.Connect, Signal.Wait, Signal.Connect
function Signal:__tostring() return "Signal " .. self._name end

function E.fire(sig, ...)
    if #sig._list > 0 then
        for _, conn in table.clone(sig._list) do
            if conn.Connected then E.start(conn._ctx, conn._fn, ...) end
        end
    end
    if #sig._waiting > 0 then
        local w = sig._waiting
        sig._waiting = {}
        for _, co in w do E.resume(co, ...) end
    end
end
function E.listening(sig) return sig ~= nil and (#sig._list > 0 or #sig._waiting > 0) end
-- Drop every listener (used when an Instance is destroyed).
function E.closeSignal(sig)
    for _, conn in table.clone(sig._list) do conn:Disconnect() end
end
E.Signal = Signal

---------------------------------------------------------------- globals
local startUnix = pl.unix() - pl.now()
local globals = {
    assert = assert, error = error, ipairs = ipairs, next = next, pairs = pairs, pcall = pcall, xpcall = xpcall,
    select = select, tonumber = tonumber, tostring = tostring, type = type, typeof = typeOf, unpack = unpack,
    rawget = rawget, rawset = rawset, rawequal = rawequal, rawlen = rawlen, getmetatable = getmetatable,
    setmetatable = setmetatable, newproxy = newproxy, getfenv = getfenv, setfenv = setfenv, gcinfo = gcinfo,
    math = math, string = string, table = table, coroutine = coroutine, utf8 = utf8, os = os, bit32 = bit32,
    buffer = buffer, debug = debug, vector = vector, task = E.task, _VERSION = "Luau",
}
for _, lib in { math, string, table, coroutine, utf8, os, bit32, buffer, debug } do
    if not table.isfrozen(lib) then table.freeze(lib) end
end
function globals.print(...) pl.log("info", join(...)) end
function globals.warn(...) pl.log("warn", join(...)) end
function globals.tick() return startUnix + pl.now() end
function globals.time() return pl.now() end
globals.elapsedTime = globals.time
-- The legacy trio: throttled to 1/30 s the way Roblox does it.
function globals.wait(seconds)
    local elapsed = task.wait(math.max(tonumber(seconds) or 0, 1 / 30))
    return elapsed, pl.now()
end
function globals.spawn(f)
    if type(f) ~= "function" then error("spawn: function expected", 2) end
    task.delay(1 / 30, function() f(1 / 30, pl.now()) end)
end
function globals.delay(seconds, f)
    if type(f) ~= "function" then error("delay: function expected", 2) end
    local t = math.max(tonumber(seconds) or 0, 1 / 30)
    task.delay(t, function() f(t, pl.now()) end)
end
function globals.collectgarbage(what)
    if what == nil or what == "count" then return gcinfo() end
    error("collectgarbage: only \"count\" is available to scripts", 2)
end
function globals.loadstring()
    error("loadstring() is not available: emulated scripts cannot compile code at run time (as with LoadStringEnabled off in Roblox)", 2)
end
globals.shared = {}
globals._G = {}
E.globals = globals
