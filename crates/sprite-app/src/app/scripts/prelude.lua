-- What is easier in Lua, above all functions that call others: those may wait for
-- an answer of the user, which only works if there is nothing but Lua in between.
local host = ...

local unpack, pack, create = table.unpack, table.pack, coroutine.create
local resume, yield = coroutine.resume, coroutine.yield
local loadText = load

-- Questions to the user, and breaks of long scripts, go through the coroutines of
-- scripts to the app.
local function pass(thread, ok, first, ...)
  if ok and host.is_request(first) then
    return pass(thread, resume(thread, yield(first, ...)))
  elseif ok and host.takes_break() then
    yield()
    return pass(thread, resume(thread))
  end
  return ok, first, ...
end

function coroutine.resume(thread, ...)
  return pass(thread, resume(thread, ...))
end

function coroutine.wrap(f)
  local thread = create(f)
  return function(...)
    local results = pack(coroutine.resume(thread, ...))
    if not results[1] then error(results[2], 0) end
    return unpack(results, 2, results.n)
  end
end

-- Only text, as anything can be in code that is not.
function load(chunk, name, _, ...)
  return loadText(chunk, name, "t", ...)
end

-- Errors of the app come as objects, but scripts know them as texts.
local catch, catchWith = pcall, xpcall

local function readable(ok, problem, ...)
  if ok then return ok, problem, ... end
  return ok, host.error_text(problem) or problem, ...
end

function pcall(...)
  return readable(catch(...))
end

function xpcall(f, handler, ...)
  return catchWith(f, function(problem)
    return handler(host.error_text(problem) or problem)
  end, ...)
end

function print(...)
  local texts = pack(...)
  for i = 1, texts.n do texts[i] = tostring(texts[i]) end
  host.print(table.concat(texts, "\t"))
end

-- Asks the user something and waits for the answer.
function host.ask(request)
  return yield(request)
end

function app.transaction(label, f)
  if f == nil then label, f = nil, label end
  if type(f) ~= "function" then error("app.transaction() needs a function", 2) end
  local group = host.start_group()
  local results = pack(pcall(f))
  host.end_group(group, results[1], label)
  if not results[1] then error(results[2], 0) end
  return unpack(results, 2, results.n)
end

function app.alert(options)
  local request = host.alert(options)
  if request then return host.ask(request) end
end

-- Calls a listener. What goes wrong there is not the problem of whoever has caused
-- the event.
function host.tell(listener, event)
  if event.tileIndex and event.layer then event.tileset = event.layer.tileset end
  local ok, problem = pcall(listener, event)
  if host.is_stopped() then error(problem, 0) end
  if not ok then host.print_error(problem) end
end

-- Listeners that run commands don't hear of those.
local telling = {}

local function tell(before, event)
  local listeners = not telling[before] and host.listeners(before)
  if not listeners then return end
  telling[before] = true
  for _, listener in ipairs(listeners) do host.tell(listener, event) end
  telling[before] = nil
end

-- Returns whether a listener has stopped the command.
local function tellBefore(name, params)
  local stopped = false
  tell(true, { name = name, params = params or {}, stopPropagation = function() stopped = true end })
  return stopped
end

local function tellAfter(name, params)
  tell(false, { name = name, params = params or {} })
end

-- The user wants to run a command that has listeners.
function host.user_command(name)
  host.end_command(not tellBefore(name))
end

-- What the app can do. A dialog that this opens is waited for.
local function command(name)
  return setmetatable({}, {
    __index = function(_, key)
      if key == "id" then return name end
      if key == "enabled" then return host.can_command(name) end
    end,
    __call = function(_, params)
      if tellBefore(name, params) then return false end
      local can = host.can_command(name)
      local worked, request = host.run_command(name, params)
      if request then host.ask(request) end
      if can then tellAfter(name, params) end
      return worked
    end,
    __tostring = function() return "Command: " .. name end,
    __name = "Command",
  })
end

local commands = {}

app.command = setmetatable({}, {
  __index = function(_, name)
    if type(name) ~= "string" then error("id in app.command.id() must be a string", 2) end
    if not commands[name] then
      if not host.has_command(name) then error("command '" .. name .. "' not found", 2) end
      commands[name] = command(name)
    end
    return commands[name]
  end,
  __newindex = function() error("app.command can't be changed", 2) end,
})

-- Runs a line from the console.
function host.run_line(line, quiet)
  local results = pack(line())
  if results.n == 0 or quiet and results.n == 1 and (results[1] == nil or results[1] == true) then return end
  print(unpack(results, 1, results.n))
end
