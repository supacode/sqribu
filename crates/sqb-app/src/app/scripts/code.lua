-- Code from other files, which the app asks about before it hands it over.
local host = ...

local error, type, tostring = error, type, tostring
local gsub, gmatch, concat = string.gsub, string.gmatch, table.concat
local loadText, readCode, isFile = load, host.guarded(host.read_code), host.is_file

function loadfile(name, _, ...)
  local code, chunk = readCode(name)
  if not code then return nil, chunk end
  return loadText(code, chunk, "t", ...)
end

local load = loadfile

function dofile(name)
  local f, problem = load(name)
  if not f then error(problem, 0) end
  return f()
end

-- What is in here now is what every script starts with.
local loaded = { _G=_G }
for _, name in ipairs{ "string", "table", "math", "utf8", "coroutine", "io", "os" } do
  loaded[name] = _G[name]
end

local library = {
  loaded = loaded,
  preload = {},
  config = host.separator .. "\n;\n?\n!\n-\n",
  -- There is no native code.
  cpath = "",
  loadlib = function() return nil, "Native code can't be loaded.", "absent" end,
}
package, loaded.package = library, library

function library.searchpath(name, path, separator, by)
  separator, by = separator or ".", by or host.separator
  if separator ~= "" then
    name = gsub(name, gsub(separator, "%p", "%%%0"), (gsub(by, "%%", "%%%%")))
  end
  local tried = {}
  for template in gmatch(path, "[^;]+") do
    local file = gsub(template, "%?", (gsub(name, "%%", "%%%%")))
    if isFile(file) then return file end
    tried[#tried + 1] = "no file '" .. file .. "'"
  end
  return nil, concat(tried, "\n\t")
end

local searchPath, preload = library.searchpath, library.preload

library.searchers = {
  function(name)
    if preload[name] ~= nil then return preload[name], ":preload:" end
    return "no field package.preload['" .. name .. "']"
  end,
  function(name)
    if type(library.path) ~= "string" then error("'package.path' must be a string", 0) end
    local file, tried = searchPath(name, library.path)
    if not file then return tried end
    local f, problem = load(file)
    if not f then
      error("error loading module '" .. name .. "' from file '" .. file .. "':\n\t" .. problem, 0)
    end
    return f, file
  end,
}

function require(name)
  if type(name) ~= "string" and type(name) ~= "number" then
    error("bad argument #1 to 'require' (string expected)", 2)
  end
  name = tostring(name)
  if loaded[name] then return loaded[name] end
  local searchers, tried, place = library.searchers, "", 1
  if type(searchers) ~= "table" then error("'package.searchers' must be a table", 2) end
  while searchers[place] ~= nil do
    local loader, more = searchers[place](name)
    if type(loader) == "function" then
      local result = loader(name, more)
      if result ~= nil then loaded[name] = result end
      if loaded[name] == nil then loaded[name] = true end
      return loaded[name], more
    elseif type(loader) == "string" then
      tried = tried .. "\n\t" .. loader
    end
    place = place + 1
  end
  error("module '" .. name .. "' not found:" .. tried, 2)
end

local function places(folder)
  return folder .. "/?.lua;" .. folder .. "/?/init.lua"
end

local usual = places(".")
if host.separator == "/" then usual = places("/usr/local/share/lua/5.4") .. ";" .. usual end
library.path = usual

-- Has modules be found beside the script that is about to start.
function host.use_folder(folder)
  library.path = places(folder) .. ";" .. usual
end
