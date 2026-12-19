-- The player, their character, humanoid states and events, physics, touching and raycasts.
local Players = game:GetService("Players")
Players.RespawnTime = 0.5
local joined = 0
Players.PlayerAdded:Connect(function() joined += 1 end)
local player = Players.PlayerAdded:Wait()
eq(player.Character, nil)
local character = player.CharacterAdded:Wait()
eq(joined, 1) eq(player.Character, character) eq(character.Parent, workspace) eq(character.Name, player.Name)
eq(player.Name, "Player1") eq(player.DisplayName, "Player1") eq(player.UserId, 1) eq(player.Team, nil) eq(player.ClassName, "Player")
eq(player.Backpack.ClassName, "Backpack") eq(player.PlayerGui.ClassName, "PlayerGui") eq(player:FindFirstChildOfClass("PlayerScripts") ~= nil, true)
eq(Players:GetPlayers()[1], player) eq(Players:GetPlayerByUserId(1), player) eq(Players:GetPlayerByUserId(2), nil)
eq(Players:GetPlayerFromCharacter(character), player) eq(Players:GetPlayerFromCharacter(workspace), nil)
fails(function() player:GetMouse() end, "can only be called from the client")

local humanoid, root = character.Humanoid, character.HumanoidRootPart
eq(humanoid.ClassName, "Humanoid") eq(root:IsA("BasePart"), true) eq(character.PrimaryPart, root) eq(humanoid.RootPart, root)
eq(humanoid.Health, 100) eq(humanoid.MaxHealth, 100) eq(humanoid.WalkSpeed, 16) eq(humanoid.JumpPower, 50) eq(humanoid.JumpHeight, 7.2)
eq(humanoid.MoveDirection, Vector3.zero) eq(character.Head.ClassName, "Part") eq(humanoid:FindFirstChildOfClass("Animator") ~= nil, true)
task.wait(0.5)
near(root.Position.Y, 4, 0.05) eq(humanoid:GetState(), Enum.HumanoidStateType.Running) eq(humanoid.FloorMaterial, Enum.Material.Plastic)

-- Walking.
local speeds = {}
humanoid.Running:Connect(function(speed) table.insert(speeds, speed) end)
humanoid:MoveTo(Vector3.new(20, 0, 0))
task.wait(0.3)
near(humanoid.MoveDirection.X, 1) eq(humanoid.WalkToPoint, Vector3.new(20, 0, 0))
eq(humanoid.MoveToFinished:Wait(), true)
near(root.Position.X, 20, 1.1) near(speeds[1], 16) near(root.CFrame.LookVector.X, 1, 0.05)
task.wait(0.1)
eq(speeds[#speeds], 0) eq(humanoid.MoveDirection, Vector3.zero)
humanoid:Move(Vector3.new(0, 0, 1))
task.wait(0.5)
assert(root.Position.Z > 5, root.Position.Z)
humanoid:Move(Vector3.zero)
humanoid.WalkSpeed = 0
humanoid:MoveTo(Vector3.new(500, 0, 500))
humanoid.WalkSpeed = 16
humanoid:Move(Vector3.zero)

-- Jumping and states.
local states, jumps = {}, {}
humanoid.StateChanged:Connect(function(old, new) table.insert(states, new.Name) end)
humanoid.Jumping:Connect(function(active) table.insert(jumps, active) end)
local before = root.Position.Y
humanoid.Jump = true
task.wait(0.2)
assert(root.Position.Y > before + 2, root.Position.Y)
task.wait(1)
eq(table.concat(states, ","), "Jumping,Freefall,Landed,Running") eq(jumps[1], true) eq(jumps[2], false)
near(root.Position.Y, before, 0.05)
humanoid:ChangeState(Enum.HumanoidStateType.Jumping)
task.wait(0.1)
eq(humanoid:GetState(), Enum.HumanoidStateType.Jumping)
task.wait(1)
humanoid:SetStateEnabled(Enum.HumanoidStateType.Jumping, false)
eq(humanoid:GetStateEnabled(Enum.HumanoidStateType.Jumping), false)
humanoid.Jump = true
task.wait(0.2)
near(root.Position.Y, before, 0.05)
humanoid:SetStateEnabled(Enum.HumanoidStateType.Jumping, true)

-- Health.
local healths = {}
humanoid.HealthChanged:Connect(function(h) table.insert(healths, h) end)
humanoid:TakeDamage(30)
eq(humanoid.Health, 70) eq(healths[1], 70)
task.wait(1.2)
eq(humanoid.Health, 71)
local shield = Instance.new("ForceField", character)
humanoid:TakeDamage(50)
eq(humanoid.Health, 71)
shield:Destroy()
humanoid.Health = 500
eq(humanoid.Health, 100)

-- Touching: a pad the character walks onto and off again.
local pad = Instance.new("Part")
pad.Name, pad.Anchored, pad.Size, pad.Position = "Pad", true, Vector3.new(6, 1, 6), Vector3.new(60, 0.5, 60)
pad.Parent = workspace
local touched, ended = {}, 0
pad.Touched:Connect(function(hit) touched[hit.Name] = true end)
pad.TouchEnded:Connect(function() ended += 1 end)
local humanoidTouched = false
humanoid.Touched:Connect(function(hit, limb) if hit == pad then humanoidTouched = true end end)
character:PivotTo(CFrame.new(60, 6, 60))
assert(character:GetPivot().Position:FuzzyEq(Vector3.new(60, 6, 60), 1e-3)) assert(character.Head.Position:FuzzyEq(Vector3.new(60, 7.5, 60), 1e-3))
task.wait(0.5)
near(root.Position.Y, 4, 0.05)
assert(touched["Left Leg"] and touched["Right Leg"], "legs touched the pad")
eq(humanoidTouched, true) eq(#pad:GetTouchingParts() >= 2, true)
character:MoveTo(Vector3.new(100, 4, 100))
task.wait(0.3)
assert(ended >= 2, ended) eq(#pad:GetTouchingParts(), 0)

-- A loose part falls and comes to rest; an anchored one stays.
local crate, fixed = Instance.new("Part"), Instance.new("Part")
crate.Size, crate.Position, fixed.Position, fixed.Anchored = Vector3.new(2, 2, 2), Vector3.new(-40, 20, -40), Vector3.new(-50, 20, -50), true
crate.Parent, fixed.Parent = workspace, workspace
local landedOn
crate.Touched:Connect(function(hit) landedOn = hit.Name end)
task.wait(0.1)
assert(crate.AssemblyLinearVelocity.Y < -5, "falling")
task.wait(2)
near(crate.Position.Y, 1, 0.01) eq(crate.AssemblyLinearVelocity, Vector3.zero) eq(fixed.Position.Y, 20) eq(landedOn, "Baseplate")
crate:ApplyImpulse(Vector3.new(0, crate:GetMass() * 40, 0))
task.wait(0.2)
assert(crate.Position.Y > 3, crate.Position.Y)
local welded = Instance.new("Part")
welded.Position, welded.Parent = Vector3.new(-50, 23, -50), workspace
local weld = Instance.new("WeldConstraint", fixed)
weld.Part0, weld.Part1 = fixed, welded
fixed.Position = Vector3.new(-50, 30, -50)
task.wait(0.2)
eq(welded.Position, Vector3.new(-50, 33, -50))

-- Raycasts and overlap queries.
local hit = workspace:Raycast(Vector3.new(200, 50, 200), Vector3.new(0, -100, 0))
eq(hit.Instance.Name, "Baseplate") near(hit.Position.Y, 0) eq(hit.Normal, Vector3.new(0, 1, 0)) near(hit.Distance, 50) eq(hit.Material, Enum.Material.Plastic)
eq(workspace:Raycast(Vector3.new(200, 50, 200), Vector3.new(0, 100, 0)), nil) eq(workspace:Raycast(Vector3.new(200, 50, 200), Vector3.new(0, -10, 0)), nil)
local params = RaycastParams.new()
params.FilterDescendantsInstances = { workspace.Baseplate }
eq(workspace:Raycast(Vector3.new(200, 50, 200), Vector3.new(0, -100, 0), params), nil)
params.FilterType = Enum.RaycastFilterType.Include
eq(workspace:Raycast(Vector3.new(60, 50, 60), Vector3.new(0, -100, 0), params).Instance, workspace.Baseplate)
eq(workspace:Raycast(Vector3.new(60, 50, 60), Vector3.new(0, -100, 0)).Instance, pad)
pad.CanQuery = false
eq(workspace:Raycast(Vector3.new(60, 50, 60), Vector3.new(0, -100, 0)).Instance, workspace.Baseplate)
local tilted = Instance.new("Part")
tilted.Anchored, tilted.Size, tilted.CFrame, tilted.Parent = true, Vector3.new(10, 1, 10), CFrame.new(300, 10, 300) * CFrame.Angles(0, 0, math.rad(45)), workspace
local slope = workspace:Raycast(Vector3.new(300, 50, 300), Vector3.new(0, -100, 0))
eq(slope.Instance, tilted) near(slope.Normal.X, -math.sqrt(0.5), 0.01) near(slope.Normal.Y, math.sqrt(0.5), 0.01)
eq(#workspace:GetPartBoundsInBox(CFrame.new(-40, 2, -40), Vector3.new(4, 40, 4)) >= 2, true)
eq(table.find(workspace:GetPartBoundsInRadius(Vector3.new(300, 10, 300), 3), tilted) ~= nil, true)
eq(table.find(workspace:GetPartsInPart(tilted), tilted), nil)
eq(workspace.Gravity, 196.2)

-- Camera.
local camera = workspace.CurrentCamera
eq(camera.ClassName, "Camera") eq(camera.CameraSubject, humanoid) eq(camera.CameraType, Enum.CameraType.Custom) eq(camera.FieldOfView, 70)
near((camera.CFrame.Position - camera.Focus.Position).Magnitude, 12.5, 0.01)
camera.CameraType = Enum.CameraType.Scriptable
camera.CFrame = CFrame.new(0, 100, 0)
camera.FieldOfView = 90
task.wait(0.1)
eq(camera.CFrame, CFrame.new(0, 100, 0)) eq(camera.FieldOfView, 90)
camera.CameraType = Enum.CameraType.Custom

-- Seats.
local seat = Instance.new("Seat")
seat.Anchored, seat.Size, seat.Position, seat.Parent = true, Vector3.new(4, 1, 4), Vector3.new(-100, 0.5, 100), workspace
local seated
humanoid.Seated:Connect(function(active, which) seated = active and which or false end)
character:PivotTo(CFrame.new(-100, 6, 100))
task.wait(0.6)
eq(humanoid.Sit, true) eq(seat.Occupant, humanoid) eq(humanoid.SeatPart, seat) eq(seated, seat) eq(humanoid:GetState(), Enum.HumanoidStateType.Seated)
humanoid.Jump = true
task.wait(0.2)
eq(humanoid.Sit, false) eq(seat.Occupant, nil) eq(seated, false)
character:PivotTo(CFrame.new(0, 6, 0))
task.wait(0.5)

-- Death and respawn.
local died, removing = false, nil
humanoid.Died:Connect(function() died = true end)
player.CharacterRemoving:Connect(function(old) removing = old end)
humanoid.Health = 0
eq(died, true) eq(humanoid:GetState(), Enum.HumanoidStateType.Dead) eq(humanoid.Health, 0)
local fresh = player.CharacterAdded:Wait()
eq(removing, character) eq(fresh ~= character, true) eq(character.Parent, nil) eq(fresh.Humanoid.Health, 100) eq(player.Character, fresh)
eq(camera.CameraSubject, fresh.Humanoid)
-- Falling out of the world kills too.
fresh:PivotTo(CFrame.new(0, -600, 0))
fresh.Humanoid.Died:Wait()
local third = player.CharacterAdded:Wait()
player:LoadCharacter()
eq(player.Character ~= third, true)

local leaving
Players.PlayerRemoving:Connect(function(p) leaving = p end)
player:Kick("test over")
eq(leaving, player) eq(#Players:GetPlayers(), 0) eq(player.Parent, nil)
print("PASS")
