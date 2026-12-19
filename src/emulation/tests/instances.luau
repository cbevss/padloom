-- Instances: script references, every listed method and event, attributes, parts and models.
local SSS = game:GetService("ServerScriptService")
eq(script.Name, "Test") eq(script.Parent, SSS) eq(script.ClassName, "Script") eq(script:GetFullName(), "ServerScriptService.Test")
eq(typeof(script), "Instance") eq(game.Workspace, workspace) eq(workspace.Parent, game) eq(tostring(workspace), "Workspace")

local folder = Instance.new("Folder")
folder.Name = "Things"
local added, removed, descAdded, descRemoving = {}, {}, {}, {}
workspace.ChildAdded:Connect(function(c) table.insert(added, c.Name) end)
workspace.ChildRemoved:Connect(function(c) table.insert(removed, c.Name) end)
workspace.DescendantAdded:Connect(function(c) table.insert(descAdded, c.Name) end)
workspace.DescendantRemoving:Connect(function(c) table.insert(descRemoving, c.Name) end)
local ancestry = 0
folder.AncestryChanged:Connect(function(child, parent) ancestry += 1 end)
folder.Parent = workspace
eq(added[1], "Things") eq(ancestry, 1)
local part = Instance.new("Part", folder)
part.Name = "Brick"
local inner = Instance.new("Folder")
inner.Name = "Inner"
inner.Parent = part
eq(table.concat(descAdded, ","), "Things,Part,Inner")

eq(#folder:GetChildren(), 1) eq(#folder:GetDescendants(), 2) eq(folder:FindFirstChild("Brick"), part) eq(folder:FindFirstChild("Nope"), nil)
eq(folder:FindFirstChild("Inner", true), inner) eq(folder:WaitForChild("Brick"), part) eq(folder:FindFirstChildOfClass("Part"), part)
eq(folder:FindFirstChildWhichIsA("BasePart"), part) eq(folder:FindFirstChildWhichIsA("Folder", true), inner)
eq(inner:FindFirstAncestor("Things"), folder) eq(inner:FindFirstAncestorOfClass("Part"), part) eq(inner:FindFirstAncestorWhichIsA("BasePart"), part)
eq(part:IsA("BasePart"), true) eq(part:IsA("Part"), true) eq(part:IsA("Instance"), true) eq(part:IsA("Model"), false)
eq(inner:IsDescendantOf(folder), true) eq(folder:IsAncestorOf(inner), true) eq(folder:IsDescendantOf(inner), false)
eq(inner:GetFullName(), "Workspace.Things.Brick.Inner") eq(folder.Brick, part)
eq(folder:WaitForChild("Missing", 0.1), nil)
task.delay(0.1, function() Instance.new("Folder", folder).Name = "Later" end)
eq(folder:WaitForChild("Later").Name, "Later")

part:SetAttribute("Level", 3)
local attrChanged, attrSignal = nil, 0
part.AttributeChanged:Connect(function(name) attrChanged = name end)
part:GetAttributeChangedSignal("Level"):Connect(function() attrSignal += 1 end)
part:SetAttribute("Level", 4) part:SetAttribute("Tint", Color3.new(1, 0, 0))
eq(part:GetAttribute("Level"), 4) eq(attrChanged, "Tint") eq(attrSignal, 1) eq(part:GetAttributes().Tint, Color3.new(1, 0, 0))
part:SetAttribute("Tint", nil)
eq(part:GetAttribute("Tint"), nil)
fails(function() part:SetAttribute("bad name", 1) end, "not a valid attribute name")
fails(function() part:SetAttribute("T", {}) end, "not a supported attribute type")

local changed, transparency = {}, 0
part.Changed:Connect(function(prop) table.insert(changed, prop) end)
part:GetPropertyChangedSignal("Transparency"):Connect(function() transparency += 1 end)
part.Transparency = 0.5 part.Transparency = 0.5 part.Name = "Block"
eq(table.concat(changed, ","), "Transparency,Name") eq(transparency, 1)
fails(function() part:GetPropertyChangedSignal("Nope") end, "not a valid property name")

-- Part properties.
part.Anchored = true
part.Position = Vector3.new(10, 5, -3)
eq(part.Position, Vector3.new(10, 5, -3)) eq(part.CFrame.Position, part.Position)
part.Orientation = Vector3.new(0, 90, 0)
near(part.Orientation.Y, 90) near(part.CFrame.LookVector.X, -1) eq(part.Position, Vector3.new(10, 5, -3))
part.Rotation = Vector3.new(0, 0, 45)
near(part.Rotation.Z, 45)
part.CFrame = CFrame.new(1, 2, 3)
eq(part.Position, Vector3.new(1, 2, 3)) eq(part.Orientation, Vector3.zero)
part.Size = Vector3.new(2, 4, 6)
eq(part.Size, Vector3.new(2, 4, 6))
part.CanCollide = false part.CanTouch = false part.CanQuery = false
eq(part.CanCollide, false) eq(part.CanTouch, false) eq(part.CanQuery, false)
part.Material = Enum.Material.Neon part.Color = Color3.fromRGB(255, 0, 0)
eq(part.Material, Enum.Material.Neon) eq(part.Color, Color3.new(1, 0, 0)) eq(part.BrickColor.Name, "Really red")
part.Material = "Wood"
eq(part.Material, Enum.Material.Wood)
part.AssemblyLinearVelocity = Vector3.new(0, 1, 0) part.AssemblyAngularVelocity = Vector3.new(1, 0, 0)
eq(part.AssemblyLinearVelocity, Vector3.new(0, 1, 0)) eq(part.AssemblyAngularVelocity, Vector3.new(1, 0, 0)) eq(part.Transparency, 0.5)
part.PivotOffset = CFrame.new(0, 2, 0)
eq(part:GetPivot().Position, Vector3.new(1, 4, 3))
part:PivotTo(CFrame.new(0, 10, 0))
eq(part.Position, Vector3.new(0, 8, 0))
eq(part:GetMass() > 0, true)
fails(function() part.Size = 5 end, "Vector3 expected")
fails(function() part.Anchored = "yes" end, "boolean expected")
fails(function() return part.NotAProperty end, "is not a valid member of Part")
fails(function() part.NotAProperty = 1 end, "is not a valid member of Part")
fails(function() part.ClassName = "x" end, "read only")
fails(function() Instance.new("NotAClass") end, "Unable to create an Instance")
fails(function() part.GetChildren() end, "Expected ':' not '.'")
fails(function() part.Parent = part end, "its own parent")
fails(function() folder.Parent = inner end, "circular")

-- Models.
local model = Instance.new("Model")
local a, b = Instance.new("Part"), Instance.new("Part")
a.Anchored, b.Anchored = true, true
a.Size, b.Size = Vector3.new(2, 2, 2), Vector3.new(2, 2, 2)
a.Position, b.Position = Vector3.new(0, 50, 0), Vector3.new(4, 50, 0)
a.Parent, b.Parent, model.Parent = model, model, workspace
eq(model:GetPivot().Position, Vector3.new(2, 50, 0)) eq(model:GetExtentsSize(), Vector3.new(6, 2, 2))
model.PrimaryPart = a
eq(model:GetPivot().Position, Vector3.new(0, 50, 0))
model:PivotTo(CFrame.new(10, 60, 0))
eq(a.Position, Vector3.new(10, 60, 0)) eq(b.Position, Vector3.new(14, 60, 0))
model:MoveTo(Vector3.new(0, 70, 0))
eq(b.Position, Vector3.new(4, 70, 0))

-- Clone and Destroy.
local value = Instance.new("IntValue", part)
value.Value = 7
local link = Instance.new("ObjectValue", part)
link.Value = value
part:AddTag("Cloned")
local copy = part:Clone()
eq(copy.Parent, nil) eq(copy.Name, "Block") eq(copy.Size, part.Size) eq(copy:GetAttribute("Level"), 4) eq(copy:HasTag("Cloned"), true)
eq(copy.IntValue.Value, 7) eq(copy.ObjectValue.Value, copy.IntValue) eq(copy.IntValue ~= value, true)
local valueChanged
value.Changed:Connect(function(v) valueChanged = v end)
value.Value = 9.7
eq(value.Value, 9) eq(valueChanged, 9)
local destroying = false
part.Destroying:Connect(function() destroying = true end)
part:Destroy()
eq(destroying, true) eq(part.Parent, nil) eq(inner.Parent, nil) eq(#folder:GetChildren(), 1)
fails(function() part.Parent = workspace end, "locked")
assert(table.find(descRemoving, "Block"), "DescendantRemoving")
folder:ClearAllChildren()
eq(#folder:GetChildren(), 0)
folder.Parent = nil
eq(removed[#removed], "Things") eq(ancestry, 2)
for _, name in { "StringValue", "NumberValue", "BoolValue", "Vector3Value", "CFrameValue", "Color3Value", "BrickColorValue", "Configuration", "Attachment", "WeldConstraint", "MeshPart", "WedgePart", "Seat", "SpawnLocation", "Actor", "ForceField" } do
    eq(Instance.new(name).ClassName, name)
end
print("PASS")
