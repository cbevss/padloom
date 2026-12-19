-- Scripts stop when disabled or destroyed, start again when enabled, and run when cloned in.
local function counter(name)
    local value = Instance.new("IntValue")
    value.Name, value.Parent = name, workspace
    return value
end
local starts, ticks, beats = counter("Starts"), counter("Ticks"), counter("Beats")
local worker = script.Parent:WaitForChild("Worker")
task.wait(0.3)
eq(starts.Value, 1) assert(ticks.Value >= 4 and beats.Value >= 10, "the worker is running")
worker.Enabled = false
local frozenTicks, frozenBeats = ticks.Value, beats.Value
task.wait(0.3)
eq(ticks.Value, frozenTicks) eq(beats.Value, frozenBeats) eq(worker.Disabled, true)
worker.Disabled = false
task.wait(0.3)
eq(starts.Value, 2) assert(ticks.Value > frozenTicks and beats.Value > frozenBeats, "the worker runs again from the top")
local copy = worker:Clone()
copy.Name, copy.Parent = "Worker2", workspace
task.wait(0.1)
eq(starts.Value, 3) eq(copy:GetFullName(), "Workspace.Worker2")
worker:Destroy() copy:Destroy()
frozenTicks, frozenBeats = ticks.Value, beats.Value
task.wait(0.3)
eq(ticks.Value, frozenTicks) eq(beats.Value, frozenBeats)
-- A script parked in storage does not run until it is moved somewhere scripts run.
local idle = script.Parent:WaitForChild("Sleeper")
idle.Parent = game:GetService("ServerStorage")
task.wait(3)
eq(workspace:FindFirstChild("Woke"), nil)
-- Sandboxed: nothing that reaches the machine.
eq(io, nil) eq(os.execute, nil) eq(os.getenv, nil) eq(package, nil) eq(dofile, nil) eq(loadfile, nil) eq(load, nil) eq(undefinedGlobal, nil)
fails(function() string.extra = 1 end, "readonly")
fails(function() Vector3.new = nil end, "readonly")
print("PASS")
