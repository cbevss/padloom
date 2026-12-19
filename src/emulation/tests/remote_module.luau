local Shared = { loads = (_G.sharedLoads or 0) + 1 }
_G.sharedLoads = Shared.loads
assert(script.ClassName == "ModuleScript" and script.Name == "Shared" and script.Parent == game:GetService("ReplicatedStorage"))
function Shared.add(a: number, b: number): number return a + b end
Shared.event = Instance.new("BindableEvent")
Shared.fn = Instance.new("BindableFunction")
return Shared
