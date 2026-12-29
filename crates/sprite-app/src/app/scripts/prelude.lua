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

-- Runs a line from the console.
function host.run_line(line, quiet)
  local results = pack(line())
  if results.n == 0 or quiet and results.n == 1 and (results[1] == nil or results[1] == true) then return end
  print(unpack(results, 1, results.n))
end
