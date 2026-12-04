-- msvc-4x: rewrites for i386 COFF objects from MSVC 4.x. The script searches for the
-- rewrite chains that rebuild the reference function from the built one; the host's
-- checker certifies each trial rewrite through `rbit.rewrite`, and again each chain this
-- returns before anything is applied.

-- How many rewrites a chain holds at most.
local CHAIN = 3
-- How many steps an order search takes before it gives up, so a run of many
-- instructions of one form cannot make it exponential.
local ORDER_STEPS = 10000

-- The 32-bit registers in the order the checker's maps list them.
local RANK = { eax = 1, ecx = 2, edx = 3, ebx = 4, esp = 5, ebp = 6, esi = 7, edi = 8 }

local function must(value, reason)
  if value == nil then
    error(reason, 0)
  end
  return value
end

-- The function's bytes, decoded instructions and the relocations inside each.
local function view(handle, symbol)
  local code = must(handle:bytes(symbol))
  local relocations = must(handle:relocations(symbol))
  local rows = rbit.decode(handle, code)
  for _, row in ipairs(rows) do
    local inside = {}
    for _, relocation in ipairs(relocations) do
      local at = relocation.offset - row.offset
      if at >= 0 and at < #row.bytes then
        inside[#inside + 1] = at .. "@" .. relocation.target .. "@" .. relocation.kind
      end
    end
    row.relocated = table.concat(inside, ";")
  end
  return { handle = handle, code = code, rows = rows }
end

local function forms(handle, bytes)
  local list = {}
  for _, row in ipairs(rbit.decode(handle, bytes)) do
    list[#list + 1] = row.form
  end
  return table.concat(list, "\n")
end

local function joined(list)
  local text = {}
  for index, value in ipairs(list) do
    text[index] = tostring(value)
  end
  return table.concat(text, ",")
end

-- `map[index][from] = to` written as the checker reads it: `i:from:to,…`.
local function format_map(map)
  local indices = {}
  for index in pairs(map) do
    indices[#indices + 1] = index
  end
  table.sort(indices)
  local items = {}
  for _, index in ipairs(indices) do
    local froms = {}
    for from in pairs(map[index]) do
      froms[#froms + 1] = from
    end
    table.sort(froms, function(a, b)
      return RANK[a] < RANK[b]
    end)
    for _, from in ipairs(froms) do
      items[#items + 1] = index .. ":" .. from .. ":" .. map[index][from]
    end
  end
  return table.concat(items, ",")
end

-- The rename of `built_row`'s operand registers that gives `reference_row`'s, when both are the
-- same operation.
local function between(built_row, reference_row)
  if built_row.mnemonic ~= reference_row.mnemonic then
    return nil
  end
  local renames = {}
  for index = 1, math.min(#built_row.regs, #reference_row.regs) do
    local from, to = built_row.regs[index], reference_row.regs[index]
    if from ~= to then
      if renames[from] ~= nil and renames[from] ~= to then
        return nil
      end
      renames[from] = to
    end
  end
  return renames
end

local function empty(map)
  return next(map) == nil
end

local function rewrite(handle, symbol, name, flag, value)
  local args = { name, "--symbol", symbol, flag, value }
  return rbit.rewrite(handle, args), args
end

-- The order that turns `ours` into `theirs`: each of the reference's instructions taken
-- from an unused built one of the same form, trying the next candidate wherever two
-- share one, until the checker accepts an order `fits` keeps.
local function schedule(ours, theirs, symbol, loose, fits)
  if #ours.code ~= #theirs.code then
    return nil
  end
  local function key(row)
    local registers = loose and "" or table.concat(row.regs or {}, ",")
    return (row.form or "") .. "|" .. registers .. "|" .. row.relocated
  end
  local wanted, have = {}, {}
  for index, row in ipairs(theirs.rows) do
    wanted[index] = key(row)
  end
  for index, row in ipairs(ours.rows) do
    have[index] = key(row)
  end
  local used, order, steps, found = {}, {}, 0, nil
  local function place(at)
    steps = steps + 1
    if steps > ORDER_STEPS then
      return true
    end
    if at > #theirs.rows then
      local identity = true
      for index, value in ipairs(order) do
        identity = identity and value == index - 1
      end
      if identity then
        return false
      end
      local value = joined(order)
      local rewritten = rewrite(ours.handle, symbol, "schedule", "--order", value)
      if rewritten and fits(rewritten) then
        found = value
        return true
      end
      return false
    end
    for index = 1, #ours.rows do
      if not used[index] and have[index] == wanted[at] then
        used[index], order[at] = true, index - 1
        if place(at + 1) then
          return true
        end
        used[index] = false
      end
    end
    order[at] = nil
    return false
  end
  if #ours.rows == #theirs.rows then
    place(1)
  end
  return found
end

-- The instructions without the padding after them.
local function body(rows)
  local last = #rows
  while last > 0 and (rows[last].form:find("^Int3 ") or rows[last].form:find("^Nopd ")) do
    last = last - 1
  end
  return { table.unpack(rows, 1, last) }
end

-- The rename that turns `ours` into `theirs` when they differ only in the registers
-- their operands name, checked by applying it.
local function rename(ours, theirs, symbol)
  local built_rows, reference_rows = body(ours.rows), body(theirs.rows)
  if #built_rows ~= #reference_rows then
    return nil
  end
  local map = {}
  for index, built_row in ipairs(built_rows) do
    local renames = between(built_row, reference_rows[index])
    if renames == nil then
      return nil
    end
    if not empty(renames) then
      map[index - 1] = renames
    end
  end
  if empty(map) then
    return nil
  end
  local value = format_map(map)
  local rewritten = rewrite(ours.handle, symbol, "rename", "--map", value)
  if rewritten and rewritten:bytes(symbol) == theirs.code then
    return value
  end
  return nil
end

-- The sites where swapping to the other of two equal forms gives the reference's
-- run, or, when `loose`, its forms; each site is tried alone and then all at once.
local function exchange(ours, theirs, symbol, loose)
  if #ours.code ~= #theirs.code then
    return nil
  end
  local sites, free = {}, 0
  for index = 0, #ours.rows - 1 do
    if index >= free then
      for _, site in ipairs({ tostring(index), index .. ":fields" }) do
        local rewritten = rewrite(ours.handle, symbol, "exchange", "--at", site)
        local code = rewritten and rewritten:bytes(symbol)
        if code and #code == #ours.code and code ~= ours.code then
          -- The run is the built instructions from `index` to the last one the swap changed.
          local start = ours.rows[index + 1].offset
          local last = index
          for at = index, #ours.rows - 1 do
            local row = ours.rows[at + 1]
            if code:sub(row.offset + 1, row.offset + #row.bytes) ~= row.bytes then
              last = at
            end
          end
          local finish = ours.rows[last + 1].offset + #ours.rows[last + 1].bytes
          local ran, wanted = code:sub(start + 1, finish), theirs.code:sub(start + 1, finish)
          local matches
          if loose then
            local wanted_forms = forms(theirs.handle, wanted)
            matches = forms(ours.handle, ran) == wanted_forms
              and forms(ours.handle, ours.code:sub(start + 1, finish)) ~= wanted_forms
          else
            matches = ran == wanted
          end
          if matches then
            sites[#sites + 1] = site
            free = last + 1
            break
          end
        end
      end
    end
  end
  if #sites == 0 then
    return nil
  end
  local value = joined(sites)
  local rewritten = rewrite(ours.handle, symbol, "exchange", "--at", value)
  if rewritten and (loose or rewritten:bytes(symbol) == theirs.code) then
    return value
  end
  return nil
end

-- The span between the first and last instructions that differ, each of the
-- reference's taken from the first unused built one of the same form and
-- displacement, grown over the straight instructions after it until the checker
-- accepts it and it rebuilds the reference.
local function region(ours, theirs, symbol)
  local built_rows, reference_rows = ours.rows, theirs.rows
  if #built_rows ~= #reference_rows or #ours.code ~= #theirs.code then
    return nil
  end
  local first, last
  for index, row in ipairs(built_rows) do
    if row.bytes ~= reference_rows[index].bytes then
      first = first or index
      last = index
    end
  end
  if first == nil then
    return nil
  end
  local function key(row)
    return row.form .. "|" .. tostring(row.displacement or 0)
  end
  local used, order, map = {}, {}, {}
  for at = first, last do
    local reference_row, chosen = reference_rows[at], nil
    for index = first, last do
      if chosen == nil and not used[index] and key(built_rows[index]) == key(reference_row) then
        chosen = index
      end
    end
    if chosen == nil then
      return nil
    end
    used[chosen] = true
    order[#order + 1] = chosen - 1
    local renames = between(built_rows[chosen], reference_row)
    if renames == nil then
      return nil
    end
    if not empty(renames) then
      map[chosen - 1] = renames
    end
  end
  local renamed = empty(map) and "" or "/" .. format_map(map)
  for finish = last, #built_rows do
    if finish > last and built_rows[finish].flow ~= "next" then
      return nil
    end
    if finish > last then
      order[#order + 1] = finish - 1
    end
    local value = joined(order) .. renamed
    local rewritten = rewrite(ours.handle, symbol, "region", "--rewrite", value)
    if rewritten and rewritten:bytes(symbol) == theirs.code then
      return value
    end
  end
  return nil
end

-- The single rewrites that turn `built` into `reference`, or, when `loose`, into
-- code with the reference's instruction forms.
local function derive(built, reference, symbol, loose)
  local ours, theirs = view(built, symbol), view(reference, symbol)
  local fits
  if loose then
    local wanted = forms(reference, theirs.code)
    fits = function(handle)
      return forms(handle, handle:bytes(symbol)) == wanted
    end
  else
    fits = function(handle)
      return handle:bytes(symbol) == theirs.code
    end
  end
  local found = {}
  local function add(name, flag, value)
    if value ~= nil then
      found[#found + 1] = { name, "--symbol", symbol, flag, value }
    end
  end
  add("schedule", "--order", schedule(ours, theirs, symbol, loose, fits))
  if not loose then
    add("rename", "--map", rename(ours, theirs, symbol))
  end
  add("exchange", "--at", exchange(ours, theirs, symbol, loose))
  if #found == 0 and not loose then
    add("region", "--rewrite", region(ours, theirs, symbol))
  end
  return found
end

-- The chains of at most `depth` rewrites that turn `built` into `reference`. Each
-- rewrite but the last may leave the registers apart, for a later one to rename.
local function search(built, reference, symbol, depth)
  local exact = derive(built, reference, symbol, false)
  if #exact > 0 or depth <= 1 then
    return exact
  end
  local chains = {}
  for _, first in ipairs(derive(built, reference, symbol, true)) do
    local rewritten = rbit.rewrite(built, first)
    if rewritten then
      for _, rest in ipairs(search(rewritten, reference, symbol, depth - 1)) do
        local chain = { table.unpack(first) }
        for _, word in ipairs(rest) do
          chain[#chain + 1] = word
        end
        chains[#chains + 1] = chain
      end
    end
  end
  return chains
end

function propose(built, reference, symbol)
  local wanted = must(reference:bytes(symbol))
  if must(built:bytes(symbol)) == wanted then
    return {}
  end
  return search(built, reference, symbol, CHAIN)
end
