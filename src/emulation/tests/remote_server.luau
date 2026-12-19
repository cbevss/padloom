local RS = game:GetService("ReplicatedStorage")
local Shared = require(RS:WaitForChild("Shared"))
eq(Shared.loads, 1) eq(require(RS.Shared), Shared)
Shared.fromServer = true
local function make(className, name)
    local inst = Instance.new(className)
    inst.Name, inst.Parent = name, RS
    return inst
end
local ping, ask, fast = make("RemoteEvent", "Ping"), make("RemoteFunction", "Ask"), make("UnreliableRemoteEvent", "Fast")
local done = make("RemoteEvent", "Done")
fails(function() ping:FireServer(1) end, "can only be called from the client")
fails(function() ask:InvokeServer(1) end, "can only be called from the client")
fails(function() ping:FireClient("not a player") end, "must be a Player")
ping.OnServerEvent:Connect(function(player, number, payload)
    eq(player.Name, "Player1") eq(payload.nested.list[2], 2) eq(payload.callback, nil) eq(payload.part, workspace.Baseplate) eq(payload.where, Vector3.new(1, 2, 3))
    ping:FireClient(player, number + 1, payload)
end)
ask.OnServerInvoke = function(player, x)
    task.wait(0.05)
    if x == "fail" then error("the server refused") end
    return x * 2, player.Name
end
fast.OnServerEvent:Connect(function(player, n) fast:FireAllClients(n * 10) end)
done.OnServerEvent:Connect(function(player)
    eq(ask:InvokeClient(player, "hi"), "hi!")
    print("SERVER OK")
    done:FireAllClients()
end)
