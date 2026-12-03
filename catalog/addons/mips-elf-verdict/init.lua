-- mips-elf-verdict: a verdict hook for MIPS ELF objects. The engine masks a relocated
-- field when it compares a function with its reference, so two functions can read as a
-- match while a relocation's addend, kept in the relocated instruction, differs. This
-- script reads both objects' relocations and demotes the match where an addend or a
-- file-local data reference differs, by the data's bytes and the relocations inside it
-- where both objects define it as a data symbol, else by its size. It checks only a
-- reference object: a function carved from a linked binary has no relocations to compare,
-- so it agrees there.

-- R_MIPS_32, R_MIPS_26, R_MIPS_HI16, R_MIPS_LO16, R_MIPS_GPREL16, the types whose
-- field the engine masks.
local WORD, JUMP, HI16, LO16, GPREL16 = 2, 4, 5, 6, 7

-- Compiler-made local labels: `$12`, `@12`. Their numbers vary between builds, so only
-- what they stand for is compared.
local function isLocalLabel(name)
  return name:match("^%$%d+$") ~= nil or name:sub(1, 1) == "@"
end

-- The addend of a relocation: the explicit one, else the field the instruction holds.
local function addend(handle, code, relocation)
  if relocation.addend ~= nil then
    return relocation.addend
  end
  local word = code:sub(relocation.offset + 1, relocation.offset + 4)
  if #word < 4 then
    return nil
  end
  local kind = relocation.raw
  if kind == HI16 or kind == LO16 or kind == GPREL16 or kind == JUMP then
    local row = rbit.decode(handle, word)[1]
    if row ~= nil and row.immediate ~= nil then
      return row.immediate
    end
  end
  if kind == WORD then
    return word
  end
  return nil
end

-- What each symbol of the object is, by name.
local function symbolsByName(handle)
  local byName = {}
  for _, symbol in ipairs(handle:symbols()) do
    byName[symbol.name] = symbol
  end
  return byName
end

-- Why two file-local data symbols differ, or nil. A relocation inside the data is compared
-- by offset, type and target, a target that is itself a local label by its shape only.
local function dataDiffers(built, have, reference, want)
  if built.bytes ~= reference.bytes then
    return string.format("local data %s differs in bytes from the original %s", have, want)
  end
  local inside = {}
  for _, relocation in ipairs(reference.relocations) do
    inside[relocation.offset] = relocation
  end
  for _, relocation in ipairs(built.relocations) do
    local original = inside[relocation.offset]
    if original == nil or original.raw ~= relocation.raw then
      return string.format("local data %s differs in its relocation at +0x%x from the original %s",
        have, relocation.offset, want)
    end
    if not (isLocalLabel(original.target) and isLocalLabel(relocation.target))
        and original.target ~= relocation.target then
      return string.format("local data %s refers to %s at +0x%x, the original %s to %s", have,
        relocation.target, relocation.offset, want, original.target)
    end
    inside[relocation.offset] = nil
  end
  if next(inside) ~= nil then
    return string.format("local data %s lacks a relocation of the original %s", have, want)
  end
  return nil
end

-- Why the file-local label a relocation refers to differs from the original's, or nil: by
-- the data it names where both objects define data there, else by symbol size.
local function labelDiffers(input, have, want, offset, builtSymbols, referenceSymbols)
  local haveData = input.built:data(have.target)
  local wantData = input.reference:data(want.target)
  if haveData ~= nil and wantData ~= nil then
    return dataDiffers(haveData, have.target, wantData, want.target)
  end
  local haveSymbol, wantSymbol = builtSymbols[have.target], referenceSymbols[want.target]
  local haveSize = haveSymbol and haveSymbol.size
  local wantSize = wantSymbol and wantSymbol.size
  if haveSize ~= wantSize then
    return string.format("local %s at +0x%x differs from the original %s", have.target,
      offset, want.target)
  end
  return nil
end

local function rows(handle, symbol)
  local code = handle:bytes(symbol)
  local found = handle:relocations(symbol)
  if code == nil or found == nil then
    return nil
  end
  local byOffset = {}
  for _, relocation in ipairs(found) do
    byOffset[relocation.offset] = relocation
  end
  return code, byOffset, found
end

function verdict(input)
  if input.reference == nil then
    return nil
  end
  local builtCode, built, builtList = rows(input.built, input.symbol)
  local referenceCode, reference, referenceList = rows(input.reference, input.symbol)
  if builtCode == nil or referenceCode == nil then
    return nil
  end
  local builtSymbols = symbolsByName(input.built)
  local referenceSymbols = symbolsByName(input.reference)

  for _, want in ipairs(referenceList) do
    local offset = want.offset
    local have = built[offset]
    if have == nil or have.raw ~= want.raw then
      return string.format("relocation at +0x%x differs in kind", offset)
    end
    local haveAddend = addend(input.built, builtCode, have)
    local wantAddend = addend(input.reference, referenceCode, want)
    if haveAddend ~= wantAddend then
      return string.format("relocation at +0x%x has addend %s, the original %s", offset,
        tostring(haveAddend), tostring(wantAddend))
    end
    if isLocalLabel(want.target) or isLocalLabel(have.target) then
      local reason = labelDiffers(input, have, want, offset, builtSymbols, referenceSymbols)
      if reason ~= nil then
        return reason
      end
    end
  end
  for _, have in ipairs(builtList) do
    local offset = have.offset
    if reference[offset] == nil then
      return string.format("relocation at +0x%x has no original", offset)
    end
  end
  return nil
end
