-- mwccps2: the source hook for projects that build PS2 code with MW CodeWarrior.
--
-- A source may name its own compiler and options in comment lines within its first four
-- lines:
--
--   // COMPILER: mwcps2-3.0-011126
--   // FLAGS: -inline off
--
-- The compiler id is one of decomp.me's PS2 compilers, `decompme/ps2/<id>`, and the flags are
-- appended to the step's own arguments. Every mwccps2 compile also prints "Environment
-- variable 'MWCIncludes' not found" unless the variable is set, so a step that compiles with
-- mwccps2 gets `MWCIncludes`, set to the current directory; no source uses `#include <...>`.

local CATALOG = "decompme/ps2/"
local HEADER_LINES = 4

-- The value of each `// COMPILER:` and `// FLAGS:` line in the first four lines of `text`.
local function header(text)
  local found = {}
  local count = 0
  for line in (text .. "\n"):gmatch("([^\n]*)\n") do
    count = count + 1
    if count > HEADER_LINES then break end
    local key, value = line:match("^%s*//%s*(%u+):%s*(.-)%s*$")
    if key == "COMPILER" or key == "FLAGS" then found[key] = value end
  end
  return found
end

local function is_mwccps2(compiler)
  return compiler:find("mwcps2", 1, true) ~= nil or compiler:find("mwccps2", 1, true) ~= nil
end

function source(input)
  local found = header(input.bytes)
  local result = {}
  local compiler = input.compiler
  if found.COMPILER and found.COMPILER ~= "" then
    compiler = CATALOG .. found.COMPILER
    result.compiler = compiler
  end
  if found.FLAGS then
    local flags = {}
    for flag in found.FLAGS:gmatch("%S+") do flags[#flags + 1] = flag end
    if #flags > 0 then result.append_args = flags end
  end
  if is_mwccps2(compiler) then result.env = { MWCIncludes = "." } end
  if next(result) == nil then return nil end
  return result
end
