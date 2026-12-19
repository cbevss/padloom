-- Server-side services.
local Players, Run, Tween, Lighting = game:GetService("Players"), game:GetService("RunService"), game:GetService("TweenService"), game:GetService("Lighting")
for _, name in { "Players", "Workspace", "ReplicatedStorage", "ServerStorage", "ServerScriptService", "RunService", "UserInputService", "TweenService", "Lighting", "SoundService", "HttpService", "DataStoreService", "MemoryStoreService", "TeleportService", "MarketplaceService", "CollectionService", "PathfindingService", "PhysicsService", "ContextActionService", "ProximityPromptService", "StarterGui", "TextChatService", "Teams", "Debris", "GuiService", "StarterPlayer", "ReplicatedFirst", "ContentProvider", "LocalizationService", "TextService", "HapticService" } do
    local service = game:GetService(name)
    eq(service.ClassName, name) eq(service.Parent, game) eq(game:GetService(name), service) eq(game:FindFirstChildOfClass(name), service)
end
-- AnimationService is not a Roblox service; animations go through Animator.
fails(function() game:GetService("AnimationService") end, "is not a valid Service name")
fails(function() game:GetService("NotAService") end, "is not a valid Service name")
fails(function() Instance.new("Players") end, "Unable to create")
eq(game:IsLoaded(), true) eq(type(game.PlaceId), "number") eq(game.Players, Players)
game:GetService("StarterPlayer").CharacterWalkSpeed = 20

eq(Run:IsServer(), true) eq(Run:IsClient(), false) eq(Run:IsStudio(), true) eq(Run:IsRunning(), true)
eq(Players.LocalPlayer, nil)
local dt = Run.Heartbeat:Wait()
near(dt, 1 / 60, 0.01)
local at, step = Run.Stepped:Wait()
eq(type(at), "number") near(step, 1 / 60, 0.01)
eq(type(Run.PreSimulation:Wait()), "number") eq(type(Run.PostSimulation:Wait()), "number")
fails(function() Run:BindToRenderStep("x", 1, function() end) end, "can only be called from the client")
local beats = 0
local beat = Run.Heartbeat:Connect(function() beats += 1 end)
task.wait(0.2)
beat:Disconnect()
assert(beats >= 10 and beats <= 14, beats)

local part = Instance.new("Part")
part.Anchored, part.Position, part.Parent = true, Vector3.new(0, 100, 0), workspace
local tween = Tween:Create(part, TweenInfo.new(0.5, Enum.EasingStyle.Linear), { Transparency = 1, Position = Vector3.new(10, 100, 0) })
eq(tween.PlaybackState, Enum.PlaybackState.Begin)
tween:Play()
eq(tween.PlaybackState, Enum.PlaybackState.Playing)
task.wait(0.25)
assert(part.Transparency > 0.3 and part.Transparency < 0.7, part.Transparency)
eq(tween.Completed:Wait(), Enum.PlaybackState.Completed)
eq(part.Transparency, 1) eq(part.Position, Vector3.new(10, 100, 0)) eq(tween.PlaybackState, Enum.PlaybackState.Completed)
local back = Tween:Create(part, TweenInfo.new(1), { Transparency = 0 })
back:Play() task.wait(0.1) back:Pause()
local paused = part.Transparency
task.wait(0.1)
eq(part.Transparency, paused) eq(back.PlaybackState, Enum.PlaybackState.Paused)
back:Cancel()
eq(back.PlaybackState, Enum.PlaybackState.Cancelled)
near(Tween:GetValue(0.5, Enum.EasingStyle.Linear, Enum.EasingDirection.In), 0.5) near(Tween:GetValue(0.5, Enum.EasingStyle.Quad, Enum.EasingDirection.In), 0.25)
fails(function() Tween:Create(part, TweenInfo.new(1), { Nope = 1 }) end, "no property named")
fails(function() Tween:Create(part, TweenInfo.new(1), { Transparency = "x" }) end, "type mismatch")

local lit = 0
Lighting.LightingChanged:Connect(function() lit += 1 end)
Lighting.ClockTime = 6.5
eq(Lighting.TimeOfDay, "06:30:00") eq(lit, 1) eq(Lighting:GetMinutesAfterMidnight(), 390)
Lighting.TimeOfDay = "18:00:00"
eq(Lighting.ClockTime, 18)
Lighting:SetMinutesAfterMidnight(60)
eq(Lighting.ClockTime, 1)
Lighting.Brightness = 2 Lighting.Ambient = Color3.new(1, 1, 1) Lighting.FogEnd = 500
eq(typeof(Lighting:GetSunDirection()), "Vector3")

local sound = Instance.new("Sound", game:GetService("SoundService"))
sound.SoundId = "rbxassetid://1"
local played = false
sound.Played:Connect(function() played = true end)
sound:Play()
eq(sound.IsPlaying, true) eq(played, true)
task.wait(0.2)
assert(sound.TimePosition > 0.1, sound.TimePosition)
sound:Pause() eq(sound.IsPlaying, false) sound:Resume() eq(sound.Playing, true)
sound:Stop()
eq(sound.IsPlaying, false) eq(sound.TimePosition, 0)
game:GetService("SoundService"):PlayLocalSound(sound)
eq(sound.IsPlaying, true)

local Http = game:GetService("HttpService")
local json = Http:JSONEncode({ name = "pad", list = { 1, 2, 3 }, nested = { on = true } })
local decoded = Http:JSONDecode(json)
eq(decoded.name, "pad") eq(#decoded.list, 3) eq(decoded.nested.on, true) eq(Http:JSONEncode({ 1, "a", false }), '[1,"a",false]')
fails(function() Http:JSONDecode("{not json") end, "Can't parse JSON")
eq(#Http:GenerateGUID(false), 36) eq(string.sub(Http:GenerateGUID(), 1, 1), "{") eq(Http:UrlEncode("a b&c"), "a%20b%26c")
fails(function() Http:GetAsync("https://example.com") end, "Http requests are not enabled")
fails(function() Http:RequestAsync({ Url = "https://example.com" }) end, "Http requests are not enabled")

local Memory = game:GetService("MemoryStoreService")
local map = Memory:GetSortedMap("Scores")
eq(map:SetAsync("a", 5, 60), true) map:SetAsync("b", { n = 1 }, 0.2)
eq(map:GetAsync("a"), 5) eq(map:GetAsync("b").n, 1)
eq(map:UpdateAsync("a", function(old) return old + 1 end, 60), 6)
eq(#map:GetRangeAsync(Enum.SortDirection.Ascending, 10), 2)
task.wait(0.3)
eq(map:GetAsync("b"), nil)
map:RemoveAsync("a") eq(map:GetAsync("a"), nil)
local queue = Memory:GetQueue("Jobs", 5)
queue:AddAsync("low", 60, 0) queue:AddAsync("high", 60, 5)
local items, id = queue:ReadAsync(1, false, 0)
eq(items[1], "high")
queue:RemoveAsync(id)
items, id = queue:ReadAsync(5, false, 0)
eq(#items, 1) eq(items[1], "low")
eq(#queue:ReadAsync(5, false, 0), 0)
local hash = Memory:GetHashMap("Flags")
hash:SetAsync("on", true, 60) eq(hash:GetAsync("on"), true) hash:RemoveAsync("on") eq(hash:GetAsync("on"), nil)

local player = Players:GetPlayers()[1] or Players.PlayerAdded:Wait()
local Teleport = game:GetService("TeleportService")
local failedPlace
Teleport.TeleportInitFailed:Connect(function(who, result, message, place) failedPlace = place end)
fails(function() Teleport:TeleportAsync(123, { player }) end, "single local place")
task.wait()
eq(failedPlace, 123)
fails(function() Teleport:ReserveServer(123) end, "reserved servers")
Teleport:Teleport(55, player)

local Market = game:GetService("MarketplaceService")
eq(Market:UserOwnsGamePassAsync(player.UserId, 1), false) eq(Market:PlayerOwnsAsset(player, 1), false)
task.defer(function() Market:PromptGamePassPurchase(player, 77) end)
local who, pass, bought = Market.PromptGamePassPurchaseFinished:Wait()
eq(who, player) eq(pass, 77) eq(bought, false)
task.defer(function() Market:PromptProductPurchase(player, 5) end)
local userId, product, purchased = Market.PromptProductPurchaseFinished:Wait()
eq(userId, player.UserId) eq(product, 5) eq(purchased, false)
Market.ProcessReceipt = function() return Enum.ProductPurchaseDecision.PurchaseGranted end
fails(function() Market:GetProductInfo(1) end, "cannot reach")

local Collection = game:GetService("CollectionService")
local tagAdded, tagRemoved = 0, 0
Collection:GetInstanceAddedSignal("Hot"):Connect(function() tagAdded += 1 end)
Collection:GetInstanceRemovedSignal("Hot"):Connect(function() tagRemoved += 1 end)
Collection:AddTag(part, "Hot")
local second = Instance.new("Part")
second:AddTag("Hot")
eq(#Collection:GetTagged("Hot"), 1)
second.Parent = workspace
eq(#Collection:GetTagged("Hot"), 2) eq(tagAdded, 2) eq(Collection:HasTag(part, "Hot"), true) eq(Collection:GetTags(part)[1], "Hot") eq(Collection:GetAllTags()[1], "Hot")
Collection:RemoveTag(part, "Hot") second:Destroy()
eq(#Collection:GetTagged("Hot"), 0) eq(tagRemoved, 2)

local wall = Instance.new("Part")
wall.Anchored, wall.Size, wall.Position, wall.Parent = true, Vector3.new(4, 20, 40), Vector3.new(60, 10, 100), workspace
local Pathfinding = game:GetService("PathfindingService")
local path = Pathfinding:CreatePath({ AgentRadius = 2, AgentHeight = 5 })
path:ComputeAsync(Vector3.new(40, 3, 100), Vector3.new(80, 3, 100))
eq(path.Status, Enum.PathStatus.Success)
local points = path:GetWaypoints()
assert(#points > 4, #points)
eq(points[#points].Position, Vector3.new(80, 3, 100)) eq(points[1].Action, Enum.PathWaypointAction.Walk)
local detour = 0
for _, point in points do
    assert(not (math.abs(point.Position.X - 60) < 2 and math.abs(point.Position.Z - 100) < 20), "a waypoint is inside the wall")
    detour = math.max(detour, math.abs(point.Position.Z - 100))
end
assert(detour > 20, detour)
local blocked = Pathfinding:FindPathAsync(Vector3.new(40, 3, 100), Vector3.new(60, 3, 100))
eq(blocked.Status, Enum.PathStatus.FailFinishNotEmpty) eq(#blocked:GetWaypoints(), 0)

local Physics = game:GetService("PhysicsService")
Physics:RegisterCollisionGroup("Ghosts")
eq(Physics:IsCollisionGroupRegistered("Ghosts"), true) eq(Physics:CollisionGroupsAreCollidable("Ghosts", "Default"), true)
Physics:CollisionGroupSetCollidable("Ghosts", "Default", false)
eq(Physics:CollisionGroupsAreCollidable("Default", "Ghosts"), false) eq(#Physics:GetRegisteredCollisionGroups(), 2)
fails(function() Physics:CollisionGroupSetCollidable("Nope", "Default", true) end, "not a registered collision group")
local ghost = Instance.new("Part")
ghost.CollisionGroup, ghost.Position, ghost.Parent = "Ghosts", Vector3.new(200, 3, 200), workspace
task.wait(1)
assert(ghost.Position.Y < -5, "a part in a non-colliding group falls through the baseplate")
Physics:UnregisterCollisionGroup("Ghosts")
eq(Physics:IsCollisionGroupRegistered("Ghosts"), false)

local StarterGui = game:GetService("StarterGui")
StarterGui:SetCore("SendNotification", { Title = "Hello", Text = "from a test" })
StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Backpack, false)
eq(StarterGui:GetCoreGuiEnabled(Enum.CoreGuiType.Backpack), false) eq(StarterGui:GetCoreGuiEnabled(Enum.CoreGuiType.Chat), true)
StarterGui:SetCore("TopbarEnabled", false) eq(StarterGui:GetCore("TopbarEnabled"), false)
fails(function() StarterGui:SetCore("NotACoreThing", 1) end, "has not been registered")

local Teams = game:GetService("Teams")
local team = Instance.new("Team", Teams)
team.Name, team.TeamColor = "Red", BrickColor.new("Bright red")
local joined
team.PlayerAdded:Connect(function(p) joined = p end)
player.Team = team
eq(joined, player) eq(team:GetPlayers()[1], player) eq(Teams:GetTeams()[1], team) eq(player.TeamColor, team.TeamColor) eq(player.Neutral, false)
player.Team = nil
eq(#team:GetPlayers(), 0) eq(player.Neutral, true)

local junk = Instance.new("Part")
junk.Anchored, junk.Parent = true, workspace
game:GetService("Debris"):AddItem(junk, 0.2)
task.wait(0.1) eq(junk.Parent, workspace)
task.wait(0.2) eq(junk.Parent, nil)

local top = game:GetService("GuiService"):GetGuiInset()
eq(top, Vector2.new(0, 36))
local First = game:GetService("ReplicatedFirst")
eq(First:IsDefaultLoadingGuiRemoved(), false) First:RemoveDefaultLoadingScreen() eq(First:IsDefaultLoadingGuiRemoved(), true)
local fetched = {}
game:GetService("ContentProvider"):PreloadAsync({ sound, "rbxassetid://2" }, function(id, status) fetched[id] = status end)
eq(fetched["rbxassetid://1"], Enum.AssetFetchStatus.Success) eq(fetched["rbxassetid://2"], Enum.AssetFetchStatus.Success)
local translator = game:GetService("LocalizationService"):GetTranslatorForPlayerAsync(player)
eq(translator.LocaleId, "en-us") eq(translator:Translate(workspace, "Hello"), "Hello")
local TextService = game:GetService("TextService")
local size = TextService:GetTextSize("Hello", 20, Enum.Font.SourceSans, Vector2.new(1000, 1000))
assert(size.X > 20 and size.Y >= 20, tostring(size))
eq(TextService:FilterStringAsync("hi there", player.UserId):GetNonChatStringForBroadcastAsync(), "hi there")
local Haptic = game:GetService("HapticService")
eq(Haptic:IsVibrationSupported(Enum.UserInputType.Gamepad1), false)
Haptic:SetMotor(Enum.UserInputType.Gamepad1, Enum.VibrationMotor.Large, 0.5)
eq(Haptic:GetMotor(Enum.UserInputType.Gamepad1, Enum.VibrationMotor.Large), 0.5)

-- Scripts only run where Roblox runs them: not in ServerStorage.
local stored = Instance.new("Folder", game:GetService("ServerStorage"))
eq(stored.Parent, game:GetService("ServerStorage"))
local character = player.Character or player.CharacterAdded:Wait()
eq(character:WaitForChild("Humanoid").WalkSpeed, 20)
game:BindToClose(function() print("closing") end)
print("PASS")
