-- A LocalScript: input, the mouse, GUI buttons, the camera, tools, prompts, chat and animation.
local Players, Run, UIS, CAS = game:GetService("Players"), game:GetService("RunService"), game:GetService("UserInputService"), game:GetService("ContextActionService")
local VIM = game:GetService("VirtualInputManager")
local player = Players.LocalPlayer
eq(player.Name, "Player1") eq(script.ClassName, "LocalScript") eq(script.Parent, player.PlayerScripts) eq(script.Name, "Test")
eq(Run:IsClient(), true) eq(Run:IsServer(), false)
fails(function() game:GetService("DataStoreService"):GetDataStore("x") end, "can only be called from the server")
local character = player.Character or player.CharacterAdded:Wait()
local humanoid, root = character:WaitForChild("Humanoid"), character:WaitForChild("HumanoidRootPart")
near(Run.RenderStepped:Wait(), 1 / 60, 0.01)
local rendered = 0
Run:BindToRenderStep("Count", Enum.RenderPriority.Camera.Value, function(dt) rendered += 1 end)
task.wait(0.1)
Run:UnbindFromRenderStep("Count")
local sofar = rendered
task.wait(0.1)
assert(sofar >= 5 and rendered == sofar, rendered)

-- Keyboard.
local began, ended, changed = {}, {}, 0
UIS.InputBegan:Connect(function(input, processed) table.insert(began, { input = input, processed = processed }) end)
UIS.InputEnded:Connect(function(input) table.insert(ended, input) end)
UIS.InputChanged:Connect(function(input) if input.UserInputType == Enum.UserInputType.MouseMovement then changed += 1 end end)
VIM:SendKeyEvent(true, Enum.KeyCode.E, false, game)
task.wait(0.05)
eq(#began, 1) eq(began[1].input.KeyCode, Enum.KeyCode.E) eq(began[1].input.UserInputType, Enum.UserInputType.Keyboard)
eq(began[1].input.UserInputState, Enum.UserInputState.Begin) eq(began[1].processed, false) eq(UIS:IsKeyDown(Enum.KeyCode.E), true)
eq(#UIS:GetKeysPressed(), 1) eq(UIS:GetLastInputType(), Enum.UserInputType.Keyboard) eq(typeof(began[1].input), "InputObject")
VIM:SendKeyEvent(false, Enum.KeyCode.E, false, game)
task.wait(0.05)
eq(#ended, 1) eq(ended[1].UserInputState, Enum.UserInputState.End) eq(UIS:IsKeyDown(Enum.KeyCode.E), false)
local jumpRequests = 0
UIS.JumpRequest:Connect(function() jumpRequests += 1 end)
local height = root.Position.Y
keypress(Enum.KeyCode.Space) task.wait(0.15) keyrelease(Enum.KeyCode.Space)
eq(jumpRequests, 1) assert(root.Position.Y > height + 1, "Space makes the character jump")
task.wait(1)
local focusLost, focusGained = 0, 0
UIS.WindowFocusReleased:Connect(function() focusLost += 1 end)
UIS.WindowFocused:Connect(function() focusGained += 1 end)
keypress(0xE8) task.wait(0.05)
eq(focusLost, 1) eq(focusGained, 1)
keyrelease(0xE8) task.wait(0.05)
eq(UIS.KeyboardEnabled, true) eq(UIS.MouseEnabled, true) eq(UIS.GamepadEnabled, false) eq(#UIS:GetConnectedGamepads(), 0)
eq(UIS:IsGamepadButtonDown(Enum.UserInputType.Gamepad1, Enum.KeyCode.ButtonA), false) eq(UIS:GetStringForKeyCode(Enum.KeyCode.Q), "Q")

-- Walking with W, relative to the camera.
local start = root.Position
keypress(0x57) task.wait(0.5)
assert(humanoid.MoveDirection.Magnitude > 0.9, "W moves") assert((root.Position - start).Magnitude > 5, "the character walked")
local forward = workspace.CurrentCamera.CFrame.LookVector
assert(humanoid.MoveDirection:Dot(Vector3.new(forward.X, 0, forward.Z).Unit) > 0.95, "forward is where the camera looks")
keyrelease(0x57) task.wait(0.1)
eq(humanoid.MoveDirection, Vector3.zero)

-- Bound actions sink the input.
local actions = {}
CAS:BindAction("Fire", function(name, state, input)
    table.insert(actions, name .. state.Name .. input.KeyCode.Name)
    return Enum.ContextActionResult.Sink
end, false, Enum.KeyCode.F, Enum.KeyCode.ButtonR2)
eq(CAS:GetBoundActionInfo("Fire").inputTypes[1], Enum.KeyCode.F) eq(CAS:GetAllBoundActionInfo().Fire ~= nil, true)
began = {}
keypress(Enum.KeyCode.F) task.wait(0.05) keyrelease(Enum.KeyCode.F) task.wait(0.05)
eq(table.concat(actions, ","), "FireBeginF,FireEndF") eq(began[1].processed, true)
CAS:BindActionAtPriority("Pass", function() return Enum.ContextActionResult.Pass end, false, 3000, Enum.KeyCode.F)
CAS:UnbindAction("Fire")
began = {}
keypress(Enum.KeyCode.F) task.wait(0.05) keyrelease(Enum.KeyCode.F) task.wait(0.05)
eq(#actions, 2) eq(began[1].processed, false)
CAS:UnbindAllActions()

-- The mouse.
local mouse = player:GetMouse()
local moves, downs, ups = 0, 0, 0
mouse.Move:Connect(function() moves += 1 end)
mouse.Button1Down:Connect(function() downs += 1 end)
mouse.Button1Up:Connect(function() ups += 1 end)
VIM:SendMouseMoveEvent(400, 500, game)
task.wait(0.05)
eq(UIS:GetMouseLocation(), Vector2.new(400, 500)) eq(mouse.X, 400) eq(mouse.Y, 500 - 36) eq(mouse.ViewSizeX, 800) assert(moves >= 1 and changed >= 1)
eq(typeof(mouse.Hit), "CFrame") eq(typeof(mouse.UnitRay), "Ray")
eq(mouse.Target:IsA("BasePart"), true) eq(mouse.Target.Anchored, true)
VIM:SendMouseButtonEvent(400, 500, 0, true, game, 0) task.wait(0.05)
eq(UIS:IsMouseButtonPressed(Enum.UserInputType.MouseButton1), true) eq(downs, 1)
VIM:SendMouseButtonEvent(400, 500, 0, false, game, 0) task.wait(0.05)
eq(ups, 1)

-- GUI.
local gui = Instance.new("ScreenGui", player.PlayerGui)
local button = Instance.new("TextButton")
button.Position, button.Size, button.Text, button.Parent = UDim2.fromOffset(100, 100), UDim2.new(0, 200, 0, 50), "Press", gui
eq(button.AbsolutePosition, Vector2.new(100, 100)) eq(button.AbsoluteSize, Vector2.new(200, 50)) eq(gui.AbsoluteSize, Vector2.new(800, 564))
local label = Instance.new("TextLabel", button)
label.Size, label.AnchorPoint, label.Position = UDim2.fromScale(0.5, 0.5), Vector2.new(0.5, 0.5), UDim2.fromScale(0.5, 0.5)
eq(label.AbsolutePosition, Vector2.new(150, 112.5)) eq(label.AbsoluteSize, Vector2.new(100, 25))
local log = {}
for _, name in { "MouseEnter", "MouseLeave", "MouseButton1Down", "MouseButton1Up", "MouseButton1Click", "MouseButton2Click", "Activated" } do
    button[name]:Connect(function() table.insert(log, name) end)
end
began, downs = {}, 0
mousemoveabs(150, 160) task.wait(0.05)
mouse1press() task.wait(0.05) mouse1release() task.wait(0.05)
mouse2press() task.wait(0.05) mouse2release() task.wait(0.05)
mousemoveabs(600, 400) task.wait(0.05)
eq(table.concat(log, ","), "MouseEnter,MouseButton1Down,MouseButton1Up,MouseButton1Click,Activated,MouseButton2Click,MouseLeave")
eq(began[1].processed, true) eq(downs, 0)
-- Pressing on the button and letting go elsewhere is not a click.
log = {}
mousemoveabs(150, 160) task.wait(0.05) mouse1press() task.wait(0.05) mousemoveabs(600, 400) task.wait(0.05) mouse1release() task.wait(0.05)
eq(table.find(log, "MouseButton1Click"), nil) eq(table.find(log, "MouseButton1Up") ~= nil, true)
button.Visible = false
log = {}
mousemoveabs(150, 160) task.wait(0.05) mouse1click() task.wait(0.05)
eq(#log, 0)
local box = Instance.new("TextBox")
box.Position, box.Size, box.Text, box.Parent = UDim2.fromOffset(100, 300), UDim2.fromOffset(200, 40), "old", gui
local lost
box.FocusLost:Connect(function(enter) lost = enter end)
mousemoveabs(150, 356) task.wait(0.05) mouse1press() task.wait(0.05) mouse1release() task.wait(0.05)
eq(box:IsFocused(), true) eq(UIS:GetFocusedTextBox(), box) eq(box.Text, "")
for _, key in { Enum.KeyCode.H, Enum.KeyCode.I, Enum.KeyCode.One } do keypress(key) task.wait(0.05) keyrelease(key) task.wait(0.05) end
eq(box.Text, "hi1")
keypress(Enum.KeyCode.Return) task.wait(0.05) keyrelease(Enum.KeyCode.Return) task.wait(0.05)
eq(lost, true) eq(box:IsFocused(), false)
gui.Enabled = false
mousemoveabs(600, 400) task.wait(0.05)

-- Camera.
local camera = workspace.CurrentCamera
eq(camera.ViewportSize, Vector2.new(800, 600))
local point, onScreen = camera:WorldToViewportPoint(camera.Focus.Position)
near(point.X, 400, 0.5) near(point.Y, 300, 0.5) near(point.Z, 12.5, 0.01) eq(onScreen, true)
local _, behind = camera:WorldToViewportPoint(camera.CFrame.Position - camera.CFrame.LookVector * 10)
eq(behind, false)
local ray = camera:ViewportPointToRay(400, 300)
near(ray.Direction:Dot(camera.CFrame.LookVector), 1) eq(ray.Origin, camera.CFrame.Position)
near(camera:WorldToScreenPoint(camera.Focus.Position).Y, 300 - 36, 0.5)
local yaw = camera.CFrame.LookVector
mouse2press() task.wait(0.05) mousemoveabs(700, 400) task.wait(0.1) mouse2release() task.wait(0.05)
assert(camera.CFrame.LookVector:Dot(yaw) < 0.95, "dragging with the right button turns the camera")

-- Tools.
local tool = Instance.new("Tool")
tool.Name, tool.RequiresHandle = "Wand", false
local toolLog = {}
for _, name in { "Equipped", "Unequipped", "Activated", "Deactivated" } do tool[name]:Connect(function() table.insert(toolLog, name) end) end
tool.Parent = player.Backpack
keypress(Enum.KeyCode.One) task.wait(0.05) keyrelease(Enum.KeyCode.One) task.wait(0.05)
eq(tool.Parent, character)
mouse1press() task.wait(0.05) mouse1release() task.wait(0.05)
humanoid:UnequipTools()
eq(tool.Parent, player.Backpack)
humanoid:EquipTool(tool) tool:Activate() tool.Parent = player.Backpack
eq(table.concat(toolLog, ","), "Equipped,Activated,Deactivated,Unequipped,Equipped,Activated,Unequipped")

-- Proximity prompts.
local post = Instance.new("Part")
post.Anchored, post.CanCollide, post.Position, post.Parent = true, false, root.Position + Vector3.new(4, 0, 0), workspace
local prompt = Instance.new("ProximityPrompt", post)
prompt.ActionText, prompt.HoldDuration = "Open", 0.2
local shown, hidden, triggered, serviceTriggered = 0, 0, nil, nil
prompt.PromptShown:Connect(function() shown += 1 end)
prompt.PromptHidden:Connect(function() hidden += 1 end)
prompt.Triggered:Connect(function(who) triggered = who end)
game:GetService("ProximityPromptService").PromptTriggered:Connect(function(which) serviceTriggered = which end)
task.wait(0.1)
eq(shown, 1)
keypress(Enum.KeyCode.E) task.wait(0.1)
eq(triggered, nil)
task.wait(0.2) keyrelease(Enum.KeyCode.E) task.wait(0.05)
eq(triggered, player) eq(serviceTriggered, prompt)
post.Position += Vector3.new(100, 0, 0)
task.wait(0.1)
eq(hidden, 1)

-- Chat.
local channel = game:GetService("TextChatService"):WaitForChild("TextChannels"):WaitForChild("RBXGeneral")
local received, chatted
channel.MessageReceived:Connect(function(message) received = message end)
player.Chatted:Connect(function(text) chatted = text end)
local sent = channel:SendAsync("hello there")
eq(received.Text, "hello there") eq(received.TextSource.UserId, player.UserId) eq(received.PrefixText, "Player1:") eq(chatted, "hello there") eq(sent.Status, Enum.TextChatMessageStatus.Success)
eq(channel:DisplaySystemMessage("Server restarting").TextSource, nil)

-- Animation.
local animation = Instance.new("Animation")
animation.AnimationId = "rbxassetid://1"
local animator = humanoid:FindFirstChildOfClass("Animator")
local track = animator:LoadAnimation(animation)
local stopped = false
track.Stopped:Connect(function() stopped = true end)
track:Play()
eq(track.IsPlaying, true) eq(animator:GetPlayingAnimationTracks()[1], track) eq(track.Animation, animation)
task.wait(1.2)
eq(stopped, true) eq(track.IsPlaying, false)
track.Looped = true
track:Play() task.wait(1.2)
eq(track.IsPlaying, true)
track:AdjustSpeed(2) track:Stop()
eq(track.IsPlaying, false)

game:GetService("StarterGui"):SetCore("SendNotification", { Title = "Client", Text = "ok" })
game:GetService("VirtualUser"):CaptureController()
game:GetService("VirtualUser"):ClickButton1(Vector2.new(0, 0))
mousemoverel(5, 5) mousescroll(1)
print("PASS")
