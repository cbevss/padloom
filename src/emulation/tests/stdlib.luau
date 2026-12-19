-- Standard libraries: math, string, table, coroutine, utf8, os, bit32, buffer, debug.
eq(math.floor(2.7), 2) eq(math.ceil(2.1), 3) eq(math.clamp(15, 0, 10), 10) eq(math.sign(-3), -1) eq(math.round(2.5), 3)
eq(math.max(1, 9, 3), 9) eq(math.min(4, 2), 2) eq(math.abs(-2), 2) eq(math.sqrt(49), 7) eq(math.pow(2, 10), 1024)
near(math.sin(math.pi / 2), 1) near(math.deg(math.pi), 180) near(math.rad(180), math.pi) near(math.atan2(1, 1), math.pi / 4)
eq(math.huge > 1e308, true) eq(math.fmod(7, 3), 1) near(math.log(8, 2), 3) near(math.exp(0), 1)
math.randomseed(1)
local r = math.random(1, 6)
assert(r >= 1 and r <= 6) assert(math.random() < 1)
eq(type(math.noise(0.5, 0.5)), "number")
eq(math.tointeger == nil, true)

eq(string.format("%d %s %.2f %5s|%x", 5, "a", 1.5, "r", 255), "5 a 1.50     r|ff")
eq(string.upper("ab") .. string.lower("CD"), "ABcd") eq(string.rep("ab", 3), "ababab") eq(string.sub("hello", 2, -2), "ell")
eq(string.len("abc"), 3) eq(("x"):rep(2), "xx") eq(string.reverse("abc"), "cba")
eq(select(2, string.gsub("a b c", " ", "_")), 2) eq((string.gsub("hello", "l+", "L")), "heLo")
eq(string.find("hello", "ll"), 3) eq(string.match("key=val", "(%w+)=(%w+)"), "key")
eq(string.byte("A"), 65) eq(string.char(72, 105), "Hi")
eq(table.concat(string.split("a,b,c", ","), "|"), "a|b|c")
local words = {}
for w in string.gmatch("one two", "%a+") do table.insert(words, w) end
eq(#words, 2)
eq(string.unpack("<i4", string.pack("<i4", -7)), -7)

local t = { 3, 1, 2 }
table.sort(t) eq(table.concat(t, ","), "1,2,3")
table.sort(t, function(a, b) return a > b end) eq(t[1], 3)
table.insert(t, 9) table.insert(t, 1, 0) eq(table.remove(t), 9) eq(table.remove(t, 1), 0) eq(#t, 3)
eq(table.find(t, 2), 2) eq(table.find(t, 42), nil)
local c = table.clone(t) c[1] = 100 eq(t[1], 3)
local frozen = table.freeze({ 1 }) eq(table.isfrozen(frozen), true)
fails(function() frozen[1] = 2 end, "readonly")
eq(#table.create(3, "x"), 3) eq(table.pack(1, nil, 3).n, 3) eq(select("#", table.unpack({ 1, 2 })), 2)
table.clear(c) eq(next(c), nil)
eq(table.concat(table.move({ 1, 2, 3 }, 2, 3, 1), ","), "2,3,3") eq(table.maxn({ 1, 2, [7] = 1 }), 7)

eq(coroutine.isyieldable(), true) eq(type(coroutine.running()), "thread")
local co = coroutine.create(function() coroutine.yield() end)
coroutine.resume(co) eq(coroutine.close(co), true) eq(coroutine.status(co), "dead")

eq(utf8.char(72, 228), "Hä") eq(utf8.len("häh"), 3) eq(utf8.codepoint("ä"), 228)
local points = 0
for _, cp in utf8.codes("aä") do points += cp end
eq(points, 97 + 228)

eq(type(os.time()), "number") eq(type(os.clock()), "number") eq(os.date("!%Y-%m-%d", 0), "1970-01-01")
eq(os.time({ year = 2020, month = 1, day = 1, hour = 0 }) > 1500000000, true) eq(os.difftime(10, 4), 6)

eq(bit32.band(12, 10), 8) eq(bit32.bor(12, 10), 14) eq(bit32.bxor(12, 10), 6) eq(bit32.lshift(1, 4), 16) eq(bit32.rshift(256, 4), 16)
eq(bit32.bnot(0), 4294967295) eq(bit32.extract(0xF0, 4, 4), 15) eq(bit32.btest(6, 2), true)

local buf = buffer.create(8)
buffer.writeu8(buf, 0, 200) buffer.writei16(buf, 1, -2) buffer.writef32(buf, 4, 1.5)
eq(buffer.readu8(buf, 0), 200) eq(buffer.readi16(buf, 1), -2) eq(buffer.readf32(buf, 4), 1.5) eq(buffer.len(buf), 8)
eq(buffer.tostring(buffer.fromstring("pad")), "pad")
fails(function() buffer.readu8(buf, 99) end, "out of bounds")

assert(string.find(debug.traceback("msg"), "msg"))
local function named() return debug.info(1, "n") end
eq(named(), "named")
eq(type(tick()), "number") eq(time() >= 0, true) eq(elapsedTime() >= 0, true)
print("PASS")
