-- What of dialogs calls functions of the script, or waits for them to close.
local host, methods = ..., (...).dialog_methods

-- Calls a function that a dialog or timer has for an event. If it fails, that is
-- said once and not again and again.
local function call(owner, name, event)
  local functions = host.functions(owner)
  local f = functions[name]
  if not f then return end
  -- One that waits for the user is not called by its timer again.
  if name == "ontick" then
    if functions.is_ticking then return end
    functions.is_ticking = true
  end
  local ok, problem = pcall(f, event)
  functions.is_ticking = nil
  if ok then return end
  problem = tostring(problem)
  local known = functions.problems or {}
  functions.problems = known
  if not known[problem] or host.is_stopping() then
    known[problem] = true
    error(problem, 0)
  end
end

-- What the app starts for an event.
host.dispatch = call

-- There is nothing that has to be asked to draw again.
function methods.repaint(dialog)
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
