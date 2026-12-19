-- Standalone Luau: one script in a plain Luau environment (the standard libraries, print, warn
-- and the task library), with none of the simulated Roblox world loaded.
local E = ...
local pl = E.pl
local ctx
local env

function E.boot(list)
    local s = list[1]
    env = setmetatable({}, { __index = E.globals, __metatable = "The metatable is locked" })
    env._G = env
    local fn, err = pl.compile(s.code, "=" .. (if s.name == "" then "Script" else s.name))
    if not fn then
        pl.log("error", tostring(err))
        return
    end
    setfenv(fn, env)
    ctx = E.newContext(nil, "standalone")
    E.start(ctx, fn)
    E.flushDeferred()
end

function E.step()
    E.wakeSleepers(pl.now())
    E.flushDeferred()
    return E.pendingTasks() > 0
end

function E.command(code)
    pl.log("info", "> " .. code)
    local fn, err = pl.compile("return " .. code, "=Command")
    if not fn then fn, err = pl.compile(code, "=Command") end
    if not fn then
        pl.log("error", tostring(err))
        return
    end
    setfenv(fn, env)
    E.start(ctx, function()
        local results = table.pack(fn())
        if results.n > 0 then pl.log("info", E.join(table.unpack(results, 1, results.n))) end
    end)
    E.flushDeferred()
end

function E.close()
    if ctx then E.killContext(ctx) end
end
