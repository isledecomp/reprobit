-- nm-symbols: a symbols hook for the output of `nm`: `ADDR T name`, the address in hex and
-- a one-letter type. It returns the code symbols, types T, t, W and w, with the type as the
-- kind and no size, so a function takes the length of the built one. Data symbols,
-- undefined ones (`U name`, which have no address) and any other line are skipped.

local CODE = { T = true, t = true, W = true, w = true }

function symbols(input)
  local list = {}
  for line in (input.bytes .. "\n"):gmatch("(.-)\r?\n") do
    local address, kind, name = line:match("^(%x+)%s+(%a)%s+(%S+)%s*$")
    if address and CODE[kind] then
      list[#list + 1] = { name = name, address = tonumber(address, 16), kind = kind }
    end
  end
  return list
end
