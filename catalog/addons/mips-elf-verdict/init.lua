-- mips-elf-verdict: a verdict hook for MIPS ELF objects. The engine masks a relocated
-- field when it compares a function with its reference, so two functions can read as a
-- match while a relocation's addend, kept in the relocated instruction, differs. This
-- script reads both objects' relocations and demotes the match where an addend or a
-- file-local data reference differs, by the data's bytes and the relocations inside it
-- where both objects define it as a data symbol, else by its size. It checks only a
-- reference object. A function carved from a linked binary has no relocations to compare, so
-- there it checks only the address bits: a HI16, LO16 or R_MIPS_26 (jal, j) relocation
-- against a symbol the step's symbol map places at an address must resolve to the field the
-- linked word holds.
--
-- It is also a score hook, so one add-on listed under both hooks ranks by what the verdict
-- uses: the count of differing words, a mismatch the verdict reports counting at its word.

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

-- Whether the object's instruction words are little-endian: its decoder reads `jal 0` from
-- the bytes 00 00 00 0c in that order only.
local function littleEndian(handle)
  local row = rbit.decode(handle, "\0\0\0\12")[1]
  return row ~= nil and row.text:sub(1, 3) == "jal"
end

-- The 32-bit value of a 4-byte instruction word.
local function wordValue(bytes, little)
  local a, b, c, d = bytes:byte(1, 4)
  if little then
    return ((d * 256 + c) * 256 + b) * 256 + a
  end
  return ((a * 256 + b) * 256 + c) * 256 + d
end

-- Why the linked word of an R_MIPS_26 relocation at `offset` does not jump to `target`, or nil.
-- The built word's field shifted by 2 is the addend A of the REL relocation, so the linked
-- word's low 26 bits must be ((S + A) >> 2) & 0x3ffffff and its upper 6 bits the built word's.
local function jumpProblem(input, code, relocation, address)
  local offset = relocation.offset
  local have = code:sub(offset + 1, offset + 4)
  local want = input.reference_bytes:sub(offset + 1, offset + 4)
  if #have < 4 or #want < 4 then
    return nil
  end
  local little = littleEndian(input.built)
  local builtWord, linkedWord = wordValue(have, little), wordValue(want, little)
  local expected = (address + (builtWord % 0x4000000) * 4) % 0x10000000
  local field = math.floor(expected / 4)
  if linkedWord % 0x4000000 ~= field then
    return string.format("jump bits at +0x%x go to 0x%x, but %s at 0x%x resolves to 0x%x", offset,
      (linkedWord % 0x4000000) * 4, relocation.target, address, expected)
  end
  if math.floor(linkedWord / 0x4000000) ~= math.floor(builtWord / 0x4000000) then
    return string.format("jump opcode at +0x%x is 0x%02x, but the built word's is 0x%02x", offset,
      math.floor(linkedWord / 0x4000000), math.floor(builtWord / 0x4000000))
  end
  return nil
end

-- Records why the linked reference differs from what each HI16, LO16 or R_MIPS_26 relocation
-- against a symbol of the step's map resolves to, by the relocation's offset. The linked
-- word's immediate is compared with the field: (S + 0x8000) >> 16 for HI16, S plus the
-- sign-extended built immediate for LO16, both in 16 bits. The engine has already matched
-- every other bit of those words. A relocation against a section symbol (`.text`) names no
-- function, so the map has no address for it and it is left unchecked.
local function linkedFieldProblems(input, add)
  local code, _, built = rows(input.built, input.symbol)
  if code == nil then
    return
  end
  for _, relocation in ipairs(built) do
    local kind = relocation.raw
    local address = input.symbol_address(relocation.target)
    if kind == JUMP and address ~= nil and relocation.target:sub(1, 1) ~= "." then
      local problem = jumpProblem(input, code, relocation, address)
      if problem ~= nil then
        add(relocation.offset, problem)
      end
    elseif (kind == HI16 or kind == LO16) and address ~= nil then
      local offset = relocation.offset
      local have = rbit.decode(input.built, code:sub(offset + 1, offset + 4))[1]
      local want = rbit.decode(input.built, input.reference_bytes:sub(offset + 1, offset + 4))[1]
      if have ~= nil and want ~= nil and have.immediate ~= nil and want.immediate ~= nil then
        local field
        if kind == HI16 then
          field = math.floor((address + 0x8000) / 0x10000) % 0x10000
        else
          field = (address + have.immediate) % 0x10000
        end
        if want.immediate % 0x10000 ~= field then
          add(offset, string.format("%s bits at +0x%x are 0x%04x, but %s at 0x%x resolves to 0x%04x",
            relocation.target, offset, want.immediate % 0x10000, relocation.target, address, field))
        end
      end
    end
  end
end

-- Why the built relocation `have` differs from the reference's `want`, or nil.
local function relocationDiffers(input, have, want, builtCode, referenceCode, builtSymbols,
                                 referenceSymbols)
  local offset = want.offset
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
    return labelDiffers(input, have, want, offset, builtSymbols, referenceSymbols)
  end
  return nil
end

-- Every mismatch of the built function with the reference, in the order the verdict reports
-- them, as `{offset, reason}` rows; none where a function cannot be read.
local function problems(input)
  local list = {}
  local function add(offset, reason)
    list[#list + 1] = { offset = offset, reason = reason }
  end
  if input.reference == nil then
    if input.symbol_address ~= nil then
      linkedFieldProblems(input, add)
    end
    return list
  end
  local builtCode, built, builtList = rows(input.built, input.symbol)
  local referenceCode, reference, referenceList = rows(input.reference, input.symbol)
  if builtCode == nil or referenceCode == nil then
    return list
  end
  local builtSymbols = symbolsByName(input.built)
  local referenceSymbols = symbolsByName(input.reference)

  for _, want in ipairs(referenceList) do
    local reason = relocationDiffers(input, built[want.offset], want, builtCode, referenceCode,
      builtSymbols, referenceSymbols)
    if reason ~= nil then
      add(want.offset, reason)
    end
  end
  for _, have in ipairs(builtList) do
    if reference[have.offset] == nil then
      add(have.offset, string.format("relocation at +0x%x has no original", have.offset))
    end
  end
  return list
end

function verdict(input)
  local first = problems(input)[1]
  if first == nil then
    return nil
  end
  return first.reason
end

-- Whether two instruction words are one instruction apart from their immediate.
local function sameShape(handle, left, right)
  local a, b = rbit.decode(handle, left)[1], rbit.decode(handle, right)[1]
  if a == nil or b == nil or a.op ~= b.op or #a.registers ~= #b.registers then
    return false
  end
  for index, register in ipairs(a.registers) do
    if register ~= b.registers[index] then
      return false
    end
  end
  return true
end

-- Whether the word at `offset` of the built function reads as the reference's, a word under a
-- relocation of the built function matching apart from the field the relocation patches.
local function wordMatches(input, builtCode, referenceCode, relocations, offset)
  local have, want = builtCode:sub(offset + 1, offset + 4), referenceCode:sub(offset + 1, offset + 4)
  if have == want then
    return true
  end
  local relocation = relocations[offset]
  if relocation == nil or #have < 4 or #want < 4 then
    return false
  end
  local kind = relocation.raw
  if kind == WORD then
    return true
  end
  if kind == JUMP or kind == HI16 or kind == LO16 or kind == GPREL16 then
    return sameShape(input.built, have, want)
  end
  return false
end

-- How many 4-byte words differ, as AoZ's fncmp counts them: a word that differs once the
-- relocated field is masked, or at which a relocation or local-data mismatch sits. A word
-- one function has and the other lacks differs.
function score(input)
  local builtCode, relocations = rows(input.built, input.symbol)
  local referenceCode = input.reference_bytes
  if input.reference ~= nil then
    referenceCode = input.reference:bytes(input.symbol)
  end
  if builtCode == nil or referenceCode == nil then
    return 0
  end
  local flagged = {}
  for _, problem in ipairs(problems(input)) do
    flagged[problem.offset - problem.offset % 4] = true
  end
  local words = math.floor(math.max(#builtCode, #referenceCode) / 4)
  local count = 0
  for index = 0, words - 1 do
    local offset = index * 4
    if flagged[offset] or not wordMatches(input, builtCode, referenceCode, relocations, offset) then
      count = count + 1
    end
  end
  return count
end
