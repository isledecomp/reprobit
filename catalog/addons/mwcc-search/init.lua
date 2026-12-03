-- mwcc-search: a variants hook for CodeWarrior C and C++ sources. `rbit variants` hands it
-- a source and the symbol being matched, and it returns whole-source rewrites of that one
-- function: the spellings and declaration orders that decide CodeWarrior's register
-- allocation and instruction order without changing what the code computes. The engine
-- compiles every rewrite through the project's own compiler and keeps the one whose
-- function bytes equal the reference's, so a rewrite that is wrong costs a compile and
-- nothing else.
--
-- The rules are listed in the order they are tried. The first block is seeded: each
-- spelling matched CodeWarrior output in earlier decompilation work, so the likeliest
-- wins are compiled first. The generic block after it is tried only once those are spent.
--
-- Each rule takes the function body and returns every body that differs from it at one
-- site. A rule never touches text outside the body of the function the symbol names.

local KEYWORDS = {
  ["if"] = true, ["for"] = true, ["while"] = true, ["switch"] = true,
  ["return"] = true, ["sizeof"] = true, ["do"] = true, ["else"] = true,
}

-- A variable or member chain: `x`, `p->count`, `a.b[i]`.
local EXPR = "[%w_%.%-%>%[%]]+"

local TYPES = {
  int = true, unsigned = true, signed = true, short = true, char = true, long = true,
  float = true, double = true, bool = true, const = true,
  u8 = true, u16 = true, u32 = true, u64 = true, s8 = true, s16 = true, s32 = true, s64 = true,
}

local CASTS = {
  "unsigned int", "unsigned short", "unsigned char", "unsigned long",
  "int", "short", "char", "long", "float", "double",
  "u8", "u16", "u32", "s8", "s16", "s32",
}

local function trim(text)
  return text:match("^%s*(.-)%s*$")
end

-- The index of the `}` closing the `{` at `open`, or nil.
local function closeOf(text, open)
  local depth, pos = 0, open
  while true do
    local at = text:find("[{}]", pos)
    if not at then
      return nil
    end
    if text:sub(at, at) == "{" then
      depth = depth + 1
    else
      depth = depth - 1
      if depth == 0 then
        return at
      end
    end
    pos = at + 1
  end
end

-- The `{` and `}` indices of the body of the function `symbol` names: the longest function
-- name in the source that the symbol contains. Nil when no function qualifies.
local function locate(source, symbol)
  local best, bestOpen
  local pos = 1
  while true do
    local from, to, name = source:find("([%a_][%w_]*)%s*%b()%s*{", pos)
    if not from then
      break
    end
    if not KEYWORDS[name] and symbol:find(name, 1, true) and (not best or #name > #best) then
      best, bestOpen = name, to
    end
    pos = to + 1
  end
  if not bestOpen then
    return nil
  end
  local close = closeOf(source, bestOpen)
  if not close then
    return nil
  end
  return bestOpen, close
end

-- Whether `body:sub(from, to)` stands as a whole operand of a condition: after `(`, `&&` or
-- `||`, and before `)`, `&&` or `||`.
local function inCondition(body, from, to)
  local before = body:sub(from - 1, from - 1)
  local before3 = body:sub(from - 3, from - 1)
  local after = body:sub(to + 1, to + 1)
  local after3 = body:sub(to + 1, to + 3)
  local opens = before == "(" or before3 == "&& " or before3 == "|| "
  local closes = after == ")" or after3 == " &&" or after3 == " ||"
  return opens and closes
end

-- Every body made by replacing one match of `pattern` with what `edit` returns for it;
-- `edit` returns nil to skip a match. It gets the captures, then the match's bounds.
local function sites(body, pattern, edit)
  local out, pos = {}, 1
  while true do
    local from, to, a, b, c = body:find(pattern, pos)
    if not from then
      break
    end
    local text = edit(a, b, c, from, to)
    if text then
      out[#out + 1] = body:sub(1, from - 1) .. text .. body:sub(to + 1)
    end
    pos = to >= from and to + 1 or from + 1
  end
  return out
end

local function append(into, more)
  for _, item in ipairs(more) do
    into[#into + 1] = item
  end
  return into
end

local function splitLines(body)
  local lines = {}
  for line in (body .. "\n"):gmatch("(.-)\n") do
    lines[#lines + 1] = line
  end
  return lines
end

local function isDecl(line)
  local first = line:match("^%s+([%a_][%w_]*)")
  return first ~= nil and TYPES[first] == true and line:find("[(){}]") == nil
    and line:find(";%s*$") ~= nil
end

-- `if (x != 0)` is `if (x)`: the test the compiler emits differs.
local function truthyForNeZero(body)
  return sites(body, "(" .. EXPR .. ") != 0%f[%W]", function(x, _, _, from, to)
    if inCondition(body, from, to) then
      return x
    end
  end)
end

local function explicitNeZero(body)
  local out = {}
  for _, word in ipairs({ "if", "while" }) do
    append(out, sites(body, "%f[%w_]" .. word .. " %((" .. EXPR .. ")%)", function(x)
      return word .. " (" .. x .. " != 0)"
    end))
  end
  return out
end

local function notForEqZero(body)
  return sites(body, "(" .. EXPR .. ") == 0%f[%W]", function(x, _, _, from, to)
    if inCondition(body, from, to) then
      return "!" .. x
    end
  end)
end

local function eqZeroForNot(body)
  return sites(body, "!(" .. EXPR .. ")%f[%W]", function(x, _, _, from, to)
    if inCondition(body, from, to) then
      return x .. " == 0"
    end
  end)
end

-- Locals take registers in declaration order: swap each adjacent pair of declarations.
local function swapDeclarations(body)
  local lines, out = splitLines(body), {}
  for i = 1, #lines - 1 do
    if isDecl(lines[i]) and isDecl(lines[i + 1]) then
      local swapped = { table.unpack(lines) }
      swapped[i], swapped[i + 1] = lines[i + 1], lines[i]
      out[#out + 1] = table.concat(swapped, "\n")
    end
  end
  return out
end

-- The `(` ... `)` header after `keyword` at `from`, and the `{` ... `}` that follows it.
local function headerAndBlock(body, from, to)
  local hs, he = body:find("^%b()", to)
  if not hs then
    return nil
  end
  local _, brace = body:find("^%s*{", he + 1)
  if not brace then
    return nil
  end
  local close = closeOf(body, brace)
  if not close then
    return nil
  end
  return hs, he, brace, close
end

local function forToWhile(body)
  local out = {}
  local pos = 1
  while true do
    local from, to = body:find("%f[%w_]for%s*%(", pos)
    if not from then
      break
    end
    local hs, he, brace, close = headerAndBlock(body, from, to)
    if hs then
      local init, cond, step = body:sub(hs + 1, he - 1):match("^(.-);(.-);(.*)$")
      if init then
        local indent = body:sub(1, from - 1):match("([ \t]*)$")
        local inner = (body:sub(brace + 1, close - 1):gsub("%s+$", ""))
        local text = ""
        if trim(init) ~= "" then
          text = trim(init) .. ";\n" .. indent
        end
        text = text .. "while (" .. (trim(cond) == "" and "1" or trim(cond)) .. ") {" .. inner
        if trim(step) ~= "" then
          text = text .. "\n" .. indent .. "    " .. trim(step) .. ";"
        end
        text = text .. "\n" .. indent .. "}"
        out[#out + 1] = body:sub(1, from - 1) .. text .. body:sub(close + 1)
      end
    end
    pos = to + 1
  end
  return out
end

local function whileToFor(body)
  local out = {}
  local pos = 1
  while true do
    local from, to = body:find("%f[%w_]while%s*%(", pos)
    if not from then
      break
    end
    local hs, he = headerAndBlock(body, from, to)
    if hs then
      local text = "for (; " .. trim(body:sub(hs + 1, he - 1)) .. "; )"
      out[#out + 1] = body:sub(1, from - 1) .. text .. body:sub(he + 1)
    end
    pos = to + 1
  end
  return out
end

local function preIncrement(body)
  return sites(body, "(" .. EXPR .. ")%+%+", function(x)
    return "++" .. x
  end)
end

local function postIncrement(body)
  return sites(body, "%+%+(" .. EXPR .. ")", function(x)
    return x .. "++"
  end)
end

local function incrementForPlusOne(body)
  return sites(body, "(" .. EXPR .. ") %+= 1;", function(x)
    return x .. "++;"
  end)
end

local FLIP = { ["<"] = ">", [">"] = "<", ["<="] = ">=", [">="] = "<=" }

-- Operand order of a compare picks which register holds which side.
local function flipCompare(body)
  return sites(body, "(" .. EXPR .. ") ([<>]=?) (" .. EXPR .. ")", function(a, op, b, from, to)
    if inCondition(body, from, to) then
      return b .. " " .. FLIP[op] .. " " .. a
    end
  end)
end

local function replaceAll(text, old, new)
  local out, pos = {}, 1
  while true do
    local from, to = text:find(old, pos, true)
    if not from then
      break
    end
    out[#out + 1] = text:sub(pos, from - 1)
    out[#out + 1] = new
    pos = to + 1
  end
  out[#out + 1] = text:sub(pos)
  return table.concat(out)
end

-- A member read twice or more is read once into a local declared first.
local function hoist(type)
  return function(body)
    local counts, order = {}, {}
    for expr in body:gmatch("%f[%w_][%a_][%w_]*%->[%a_][%w_]*") do
      if not counts[expr] then
        counts[expr] = 0
        order[#order + 1] = expr
      end
      counts[expr] = counts[expr] + 1
    end
    local indent = body:match("\n([ \t]+)%S") or "    "
    local out = {}
    for _, expr in ipairs(order) do
      if counts[expr] >= 2 then
        local local_ = "t" .. #out
        out[#out + 1] = "\n" .. indent .. type .. " " .. local_ .. " = " .. expr .. ";"
          .. replaceAll(body, expr, local_)
      end
    end
    return out
  end
end

-- Cast placement: a cast the source spells may be one the compiler does not need.
local function dropCast(body)
  local out = {}
  for _, cast in ipairs(CASTS) do
    local text = "(" .. cast .. ")"
    local pos = 1
    while true do
      local from, to = body:find(text, pos, true)
      if not from then
        break
      end
      if body:sub(from - 1, from - 1):find("[%w_]") == nil then
        out[#out + 1] = body:sub(1, from - 1) .. body:sub(to + 1)
      end
      pos = to + 1
    end
  end
  return out
end

-- Generic: a local's signedness changes the compare and extension the compiler emits.
local function localSignedness(body)
  local lines, out = splitLines(body), {}
  for i, line in ipairs(lines) do
    if isDecl(line) then
      local swapped = line:gsub("^(%s+)unsigned int ", "%1int ")
      if swapped == line then
        swapped = line:gsub("^(%s+)int ", "%1unsigned int ")
      end
      if swapped ~= line then
        local copy = { table.unpack(lines) }
        copy[i] = swapped
        out[#out + 1] = table.concat(copy, "\n")
      end
    end
  end
  return out
end

-- The rules in the order they are tried: seeded first, then generic.
local RULES = {
  { "truthy-for-ne-zero", truthyForNeZero },
  { "explicit-ne-zero", explicitNeZero },
  { "not-for-eq-zero", notForEqZero },
  { "eq-zero-for-not", eqZeroForNot },
  { "swap-declarations", swapDeclarations },
  { "for-to-while", forToWhile },
  { "while-to-for", whileToFor },
  { "pre-increment", preIncrement },
  { "post-increment", postIncrement },
  { "increment-for-plus-one", incrementForPlusOne },
  { "flip-compare", flipCompare },
  { "hoist-int", hoist("int") },
  { "hoist-unsigned", hoist("unsigned int") },
  { "drop-cast", dropCast },
  -- Generic from here: no earlier win backs these.
  { "local-signedness", localSignedness },
}

function variants(source, symbol)
  local open, close = locate(source, symbol)
  local head, body, tail
  if open then
    head, body, tail = source:sub(1, open), source:sub(open + 1, close - 1), source:sub(close)
  else
    head, body, tail = "", source, ""
  end
  local out = {}
  for _, rule in ipairs(RULES) do
    for n, rewritten in ipairs(rule[2](body)) do
      out[#out + 1] = {
        name = n == 1 and rule[1] or rule[1] .. "#" .. n,
        source = head .. rewritten .. tail,
      }
    end
  end
  return out
end
