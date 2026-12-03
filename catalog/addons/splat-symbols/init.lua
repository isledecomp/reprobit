-- splat-symbols: a symbols hook for splat's symbol_addrs.txt. Each line is
-- `name = 0xADDR; // type:func size:0x40 rom:0x1000`: the address is `0x` hex or decimal, and
-- the comment holds `key:value` attributes, of which `size` is the size and `type` the kind.
-- Other attributes are ignored. Blank lines and lines that start with `#` or `//` are
-- skipped. A line outside this syntax is an error that names its number.

-- A whole number from `0x` hex or decimal text, else nil.
local function number(text)
  local hex = text:match("^0[xX](%x+)$")
  if hex then
    return tonumber(hex, 16)
  end
  if text:match("^%d+$") then
    return tonumber(text, 10)
  end
  return nil
end

local function parse(line, at)
  local name, rest = line:match("^([^=]-)%s*=%s*(.*)$")
  if not name or name == "" then
    error(("line %d: expected `name = 0xADDR; // size:0xNN`, got %q"):format(at, line), 0)
  end
  local text, comment = rest, ""
  local semicolon = rest:find(";", 1, true)
  if semicolon then
    text, comment = rest:sub(1, semicolon - 1), rest:sub(semicolon + 1)
  end
  local address = number(text:match("^%s*(.-)%s*$"))
  if not address then
    error(("line %d: %q is not an address"):format(at, text), 0)
  end
  local entry = { name = name, address = address }
  for word in comment:gmatch("%S+") do
    local key, value = word:match("^(%w+):(.*)$")
    if key == "size" then
      entry.size = number(value)
      if not entry.size then
        error(("line %d: %q is not a size"):format(at, value), 0)
      end
    elseif key == "type" and value ~= "" then
      entry.kind = value
    end
  end
  return entry
end

function symbols(input)
  local list = {}
  local at = 0
  for raw in (input.bytes .. "\n"):gmatch("(.-)\r?\n") do
    at = at + 1
    local line = raw:match("^%s*(.-)%s*$")
    if line ~= "" and line:sub(1, 1) ~= "#" and line:sub(1, 2) ~= "//" then
      list[#list + 1] = parse(line, at)
    end
  end
  return list
end
