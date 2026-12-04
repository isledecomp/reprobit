-- swap-moves: proposes the one adjacent instruction swap that turns the built function into
-- the reference's. It reads only what `rbit` hands it, and the host's checker decides whether
-- the swap keeps the program's behaviour.

local function texts(handle, symbol)
  local code, reason = handle:bytes(symbol)
  if not code then
    error(reason)
  end
  local list = {}
  for _, line in ipairs(rbit.decode(handle, code)) do
    list[#list + 1] = line.text
  end
  return list
end

function propose(built, reference, symbol)
  local have, want = texts(built, symbol), texts(reference, symbol)
  local proposals = {}
  if #have ~= #want then
    return proposals
  end
  for i = 1, #have - 1 do
    local swapped = { table.unpack(have) }
    swapped[i], swapped[i + 1] = swapped[i + 1], swapped[i]
    if table.concat(swapped, "\n") == table.concat(want, "\n") then
      local order = {}
      for j = 1, #have do
        order[j] = tostring(j - 1)
      end
      order[i], order[i + 1] = order[i + 1], order[i]
      proposals[#proposals + 1] = { "schedule", "--symbol", symbol, "--order", table.concat(order, ",") }
    end
  end
  return proposals
end
