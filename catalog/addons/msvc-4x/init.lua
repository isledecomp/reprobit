-- msvc-4x: rewrites for i386 COFF objects from MSVC 4.x. The search is the host's
-- `rbit.propose`; the host certifies each chain it returns before anything is applied.
function propose(built, reference, symbol)
  local chains, reason = rbit.propose(built, reference, symbol)
  if not chains then
    error(reason)
  end
  return chains
end
