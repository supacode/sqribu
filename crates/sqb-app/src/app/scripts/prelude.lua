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
  -- Nothing catches it when a script is stopped.
  if not ok and host.is_stopping() then error(first, 0) end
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

function host.catch(...)
  return readable(catch(...))
end

local function unlessStopped(ok, problem, ...)
  if not ok and host.is_stopping() then error(problem, 0) end
  return ok, problem, ...
end

function pcall(...)
  return unlessStopped(host.catch(...))
end

-- For the debugger, while that is on: which coroutine goes on, and what went wrong
-- while the functions that have called each other are still there.
local plainResume = resume
local isWatched = false

local function noteProblem(thread, ok, problem, ...)
  if not ok and isWatched then host.note(problem, false, thread) end
  return ok, problem, ...
end

function host.debug(on)
  isWatched = on
  resume = not on and plainResume or function(thread, ...)
    if not host.watch(thread) then return plainResume(thread, ...) end
    return noteProblem(thread, plainResume(thread, ...))
  end
end

local close = coroutine.close

function coroutine.close(thread)
  if isWatched then host.watch(thread) end
  return close(thread)
end

-- Calls a function of a script like `host.catch`. If it `ends` there, the script does not
-- get to know of an error.
function host.try(ends, f, ...)
  if not isWatched then return host.catch(f, ...) end
  return readable(catchWith(f, function(problem)
    if isWatched then host.note(problem, ends) end
    return problem
  end, ...))
end

function host.watched(f)
  return function(...)
    local results = pack(host.try(true, f, ...))
    if not results[1] then error(results[2], 0) end
    return unpack(results, 2, results.n)
  end
end

function xpcall(f, handler, ...)
  return unlessStopped(catchWith(f, function(problem)
    if host.is_stopping() then return problem end
    return handler(host.error_text(problem) or problem)
  end, ...))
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
  local results = pack(host.try(false, f))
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
  local ok, problem = host.try(true, listener, event)
  if host.is_stopping() then error(problem, 0) end
  if not ok then host.print_error(problem) end
end

-- Listeners that run commands don't hear of those.
local telling = {}

local function tell(before, event)
  local listeners = not telling[before] and host.listeners(before)
  if not listeners then return end
  telling[before] = true
  local ok, problem = host.catch(function()
    for _, listener in ipairs(listeners) do host.tell(listener, event) end
  end)
  telling[before] = nil
  if not ok then error(problem, 0) end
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
function host.user_command(name, number)
  host.end_command(number, not tellBefore(name))
end

-- For functions of the app that reach outside of it: instead of doing something
-- that is not allowed, they return what to ask the user, and are called again after
-- that. They look again themselves whether it is allowed.
local isRequest = host.is_request

function host.guarded(f)
  local function settle(given, first, ...)
    if isRequest(first) then
      yield(first)
      return settle(given, f(unpack(given, 1, given.n)))
    end
    return first, ...
  end
  return function(...)
    return settle(pack(...), f(...))
  end
end

local runCommand = host.guarded(host.run_command)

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
      local worked, request = runCommand(name, params)
      if request then host.ask(request) end
      if can then tellAfter(name, params) end
      return worked
    end,
    __tostring = function() return "Command: " .. name end,
    __name = "Command",
  })
end

-- One that an extension has added, which can be gone tomorrow.
local function addedCommand(name)
  local function isEnabled()
    local onclick, onenabled = host.added_command(name)
    return onclick ~= nil and (onenabled == nil or not not onenabled())
  end
  return setmetatable({}, {
    __index = function(_, key)
      if key == "id" then return name end
      if key == "enabled" then return isEnabled() end
    end,
    __call = function(_, params)
      if tellBefore(name, params) or not isEnabled() then return false end
      host.added_command(name)()
      tellAfter(name, params)
      return true
    end,
    __tostring = function() return "Command: " .. name end,
    __name = "Command",
  })
end

-- Starts the scripts of an extension. If one fails, the others still get their turn.
function host.start_plugin(plugin, title, preferences, sources)
  local function try(f, ...)
    local ok, problem = host.try(true, f, ...)
    if host.is_stopping() then error(problem, 0) end
    if not ok then host.print_error(title .. ": " .. tostring(problem)) end
    return ok, problem
  end
  local function start(source)
    local script, problem = loadText(source.text, source.name, "t")
    if not script then error(problem, 0) end
    init, exit = nil, nil
    script()
    local begin = init
    if type(exit) == "function" then host.keep_exit(plugin, exit) end
    init, exit = nil, nil
    if type(begin) == "function" then begin(plugin) end
  end
  local kept
  if preferences then
    local _, values = try(function()
      local read, problem = loadText(preferences, "=__pref.lua", "t", {})
      if not read then error(problem, 0) end
      return read()
    end)
    if type(values) == "table" then kept = values end
  end
  plugin.preferences = kept or {}
  for _, source in ipairs(sources) do try(start, source) end
end

local commands = {}

app.command = setmetatable({}, {
  __index = function(_, name)
    if type(name) ~= "string" then error("id in app.command.id() must be a string", 2) end
    if not commands[name] then
      if not host.has_command(name) then
        if host.added_command(name) then return addedCommand(name) end
        error("command '" .. name .. "' not found", 2)
      end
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

local guarded, methods = host.guarded, host.methods

for name, f in pairs(host.asking_io) do io[name] = guarded(f) end
for name, f in pairs(host.asking_os) do os[name] = guarded(f) end

app.fs, app.os = host.fs, host.system
methods("AppFS").makeDirectory = guarded(host.make_folder)
methods("AppFS").makeAllDirectories = guarded(host.make_folders)
methods("AppFS").removeDirectory = guarded(host.remove_folder)

-- What it has is only asked for when a script wants it.
local see, change = guarded(host.see_clipboard), guarded(host.change_clipboard)
local function clear() change("clear") end

app.clipboard = setmetatable({}, {
  __name = "Clipboard",
  __metatable = false,
  __index = function(_, name)
    if name == "clear" then return clear end
    return see(name)
  end,
  __newindex = function(_, name, value) change(name, value) end,
})

app.open = guarded(host.open_sprite)
methods("Sprite").saveAs = guarded(host.save_sprite)
methods("Sprite").saveCopyAs = guarded(host.save_copy)
methods("Sprite").loadPalette = guarded(host.load_palette)
methods("Image").saveAs = guarded(host.save_image)
methods("Palette").saveAs = guarded(host.save_palette)

-- They can be made from files.
Sprite, Image = guarded(Sprite), guarded(Image)
Palette, ColorSpace = guarded(Palette), guarded(ColorSpace)

WebSocket = guarded(host.new_socket)

-- What the app starts for something that has arrived. If that fails, the connection
-- ends, or the same would be said again and again.
function host.receive(socket, f, ...)
  if not host.socket_listens(socket) then return end
  local ok, problem = host.try(true, f, ...)
  if ok then return end
  host.stop_socket(socket)
  error(problem, 0)
end

-- What is typed at a script that has stopped finds its variables, and can set them.
function host.scope(known, set, globals)
  return setmetatable({}, {
    __index = function(_, name)
      local held = known[name]
      if held then return held[1] end
      return globals[name]
    end,
    __newindex = function(_, name, value)
      local held = known[name]
      if not held then globals[name] = value return end
      held[1] = value
      set(name, value)
    end,
    __metatable = false,
  })
end

function host.evaluate(line)
  local results = pack(line())
  if results.n == 0 then return end
  for i = 1, results.n do results[i] = tostring(results[i]) end
  host.evaluated(table.concat(results, "\t"))
end
