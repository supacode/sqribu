-- What of dialogs calls functions of the script, or waits for them to close.
local host, methods = ..., (...).dialog_methods
-- One that also catches that the script is stopped, to clean up.
local pcall = host.catch

-- Calls a function that a dialog or timer has for an event. If it fails, that is
-- said once and not again and again.
local function call(owner, name, event, key)
  local functions = host.functions(owner)
  local f = functions[name]
  if not f then return end
  -- One that waits for the user is not called by its timer again.
  if name == "ontick" then
    if functions.is_ticking then return end
    functions.is_ticking = true
  end
  local stopped = false
  if key then
    event.stopPropagation = function() stopped = true end
  end
  local ok, problem = host.try(false, f, event)
  functions.is_ticking = nil
  if key and not stopped then host.pass_key(key) end
  if ok then return end
  problem = tostring(problem)
  local known = functions.problems or {}
  functions.problems = known
  if not known[problem] or host.is_stopping() then
    known[problem] = true
    error(problem, 0)
  end
end

-- Has canvases drawn again: all, or those that need it.
local function paint(dialog, all)
  for _, canvas in ipairs(host.canvases(dialog, all)) do
    local context = host.start_painting(dialog, canvas)
    if context then
      local ok, problem = pcall(call, dialog, canvas .. ".onpaint", { context = context })
      host.end_painting(dialog, canvas)
      if not ok then error(problem, 0) end
    end
  end
end

-- What the app starts for an event.
function host.dispatch(owner, name, event, key)
  if name == "paint" then return paint(owner, false) end
  call(owner, name, event, key)
end

function methods.repaint(dialog)
  paint(dialog, true)
  return dialog
end

function methods.show(dialog, options)
  local request = host.show(dialog, options)
  if request then host.ask(request) end
  return dialog
end

function methods.showMenu(dialog, options)
  local request = host.show_menu(dialog, options)
  if request then host.ask(request) end
  return dialog
end
