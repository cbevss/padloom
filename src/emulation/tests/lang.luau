--!strict
-- Language features: types, generics, compound assignment, interpolation, closures, varargs,
-- loops, metatables, coroutines, error handling and classes.
type Point = { x: number, y: number }
type Maybe<T> = T | nil
type Named = { name: string } & { id: number }
export type Shape = "circle" | "square"
local function push<T>(list: { T }, item: T): { T }
    table.insert(list, item)
    return list
end
local p: Point = { x = 1, y = 2 }
local m: Maybe<number> = nil
local n: Named = { name = "a", id = 1 }
local shape: Shape = "circle"
eq(#push({ 1, 2 }, 3), 3)
eq(m, nil) eq(n.id, 1) eq(shape, "circle")
eq((p :: any).x, 1)

local x = 1
x += 2 x -= 1 x *= 10 x /= 4 x //= 1 x %= 4 x ^= 2
eq(x, 1)
local s = "a"
s ..= "b"
eq(s, "ab")
eq(`{p.x}+{p.y}={p.x + p.y}`, "1+2=3")
eq(if x == 1 then "one" else "other", "one")
eq(7 // 2, 3)

local function counter()
    local c = 0
    return function()
        c += 1
        return c
    end
end
local next1, next2 = counter(), counter()
next1() next1()
eq(next1(), 3) eq(next2(), 1)

local function sum(...: number): (number, number)
    local total = 0
    for _, v in { ... } do total += v end
    return total, select("#", ...)
end
local total, count = sum(1, 2, 3, 4)
eq(total, 10) eq(count, 4)
eq(select(2, "a", "b", "c"), "b")

local acc = 0
for i = 10, 1, -3 do acc += i end
eq(acc, 22)
local i = 0
while true do
    i += 1
    if i % 2 == 0 then continue end
    if i > 7 then break end
    acc += 1
end
eq(acc, 26)
repeat i -= 1 until i <= 0
eq(i, 0)
local keys = {}
for k, v in { a = 1, b = 2 } do table.insert(keys, k .. v) end
table.sort(keys)
eq(table.concat(keys), "a1b2")
for index, value in ipairs({ "x", "y" }) do acc += index end
for key in pairs({ q = true }) do eq(key, "q") end
eq(next({ 5 }), 1)

local Vec = {}
Vec.__index = Vec
Vec.__add = function(a, b) return setmetatable({ v = a.v + b.v }, Vec) end
Vec.__eq = function(a, b) return a.v == b.v end
Vec.__lt = function(a, b) return a.v < b.v end
Vec.__len = function(a) return a.v end
Vec.__call = function(self, k) return self.v * k end
Vec.__tostring = function(a) return "Vec(" .. a.v .. ")" end
Vec.__iter = function(a) return next, { a.v, a.v * 2 } end
local a, b = setmetatable({ v = 1 }, Vec), setmetatable({ v = 2 }, Vec)
eq((a + b).v, 3) eq(a + a == b, true) eq(a < b, true) eq(#b, 2) eq(b(5), 10) eq(tostring(a), "Vec(1)")
local seen = 0
for _, v in b do seen += v end
eq(seen, 6)
eq(getmetatable(a), Vec)

local co = coroutine.create(function(first)
    local second = coroutine.yield(first + 1)
    local third = coroutine.yield(second * 2)
    return third, "done"
end)
local ok, v = coroutine.resume(co, 1)
eq(v, 2)
ok, v = coroutine.resume(co, 5)
eq(v, 10) eq(coroutine.status(co), "suspended")
local _, last, word = coroutine.resume(co, 9)
eq(last, 9) eq(word, "done") eq(coroutine.status(co), "dead")
local gen = coroutine.wrap(function() for k = 1, 3 do coroutine.yield(k) end end)
eq(gen() + gen() + gen(), 6)

local good, err = pcall(function() error("boom") end)
eq(good, false) assert(string.find(err, "boom"), err)
good, err = pcall(function() error({ code = 7 }) end)
eq(err.code, 7)
good, err = pcall(error, "plain", 0)
eq(err, "plain")
local handled
xpcall(function() local t: any = nil return t.x end, function(e) handled = e return e end)
assert(string.find(handled, "attempt to index nil"), handled)
eq(select("#", pcall(function() return 1, 2 end)), 3)
fails(function() assert(false, "nope") end, "nope")
fails(function() assert(nil) end, "assertion failed")

local Animal = {}
Animal.__index = Animal
function Animal.new(name: string) return setmetatable({ name = name }, Animal) end
function Animal:speak(): string return self.name .. " makes a sound" end
local Dog = setmetatable({}, { __index = Animal })
Dog.__index = Dog
function Dog.new(name: string)
    local self = Animal.new(name)
    return setmetatable(self, Dog)
end
function Dog:speak(): string return self.name .. " barks" end
function Dog:parent(): string return Animal.speak(self) end
local d = Dog.new("Rex")
eq(d:speak(), "Rex barks") eq(d:parent(), "Rex makes a sound")

eq(type(nil), "nil") eq(type(1), "number") eq(typeof("s"), "string") eq(typeof({}), "table") eq(typeof(print), "function")
eq(tonumber("0x10"), 16) eq(tonumber("z"), nil) eq(tostring(12), "12") eq(tostring(nil), "nil")
local raw = setmetatable({}, { __index = function() return 1 end, __newindex = function() end })
eq(raw.missing, 1) eq(rawget(raw, "missing"), nil)
raw.z = 5 eq(rawget(raw, "z"), nil)
rawset(raw, "z", 5) eq(rawget(raw, "z"), 5)
eq(rawequal(raw, raw), true) eq(rawlen({ 1, 2, 3 }), 3)
local u1, u2, u3 = unpack({ 1, 2, 3 })
eq(u1 + u2 + u3, 6)
eq(_G, _G) _G.shared_value = 4 eq(shared ~= nil, true)
fails(function() loadstring("return 1") end, "loadstring() is not available")
warn("a warning", 1)
print("PASS")
