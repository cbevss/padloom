local RS = game:GetService("ReplicatedStorage")
local Shared = require(RS:WaitForChild("Shared"))
-- One game, one copy of each module: the server's change is visible here.
eq(Shared.loads, 1) eq(Shared.fromServer, true) eq(Shared.add(2, 3), 5)
local ping, ask, fast, done = RS:WaitForChild("Ping"), RS:WaitForChild("Ask"), RS:WaitForChild("Fast"), RS:WaitForChild("Done")
fails(function() ping:FireClient(game.Players.LocalPlayer) end, "can only be called from the server")
fails(function() ping:FireAllClients() end, "can only be called from the server")
local payload = { nested = { list = { 1, 2, 3 } }, callback = function() end, part = workspace.Baseplate, where = Vector3.new(1, 2, 3) }
task.defer(function() ping:FireServer(41, payload) end)
local answer, echoed = ping.OnClientEvent:Wait()
eq(answer, 42) eq(echoed.nested.list[3], 3) eq(echoed ~= payload, true)
local doubled, name = ask:InvokeServer(21)
eq(doubled, 42) eq(name, "Player1")
fails(function() ask:InvokeServer("fail") end, "the server refused")
local got
fast.OnClientEvent:Connect(function(n) got = n end)
fast:FireServer(5)
task.wait(0.1)
eq(got, 50)
-- Events fired before anyone listens are kept for the first listener.
local early = Instance.new("RemoteEvent", RS)
early:FireServer("queued")
task.wait(0.1)

-- Bindables.
local event, fn = Shared.event, Shared.fn
local heard
event.Event:Connect(function(a, b) heard = a + b end)
event:Fire(1, 2)
eq(heard, 3)
fn.OnInvoke = function(a) return a .. "?", 2 end
local text, n = fn:Invoke("why")
eq(text, "why?") eq(n, 2)
fails(function() return fn.OnInvoke end, "callback member")

fails(function() require(RS:WaitForChild("Empty")) end, "did not return exactly one value")
fails(function() require(RS:WaitForChild("Broken")) end, "experienced an error while loading")
fails(function() require(workspace) end, "invalid argument")
fails(function() require(12345) end, "cannot download modules")
ask.OnClientInvoke = function(text) return text .. "!" end
task.defer(function() done:FireServer() end)
done.OnClientEvent:Wait()
print("PASS")
