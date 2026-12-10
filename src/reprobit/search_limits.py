"""Shared bounds for declaration discovery and automatic repair.

These values are data so CLI help can describe search limits without loading
the compiler, discovery, or repair implementations.
"""

DEFAULT_RETUNE_RADIUS = 4
DEFAULT_REPAIR_RETUNE_RADIUS = 8
# A forward declaration run spans counts 1..999, so a radius this wide lets one
# explicit retune scan the whole run; the candidate limits still cap the cost.
MAX_RETUNE_RADIUS = 999
DEFAULT_RETUNE_CANDIDATES = 64
MAX_RETUNE_CANDIDATES = 4096

DEFAULT_DISCOVERY_CANDIDATES = 64
# 505 declaration shapes, runs of 1..500 at each of three placements, 64 extern runs,
# then 64 pad shapes.
MAX_DISCOVERY_CANDIDATES = 2133
DEFAULT_DISCOVERY_WINDOW = 8

DEFAULT_RETUNE_PROBE_WINDOW = 8
MAX_RETUNE_PROBE_WINDOW = 16
DEFAULT_RETUNE_PROBE_CANDIDATES = 256
MAX_RETUNE_PROBE_CANDIDATES = 65536

MAX_REPAIR_ADJUSTMENT_ROUNDS = 24
MAX_REPAIR_CANDIDATES = DEFAULT_RETUNE_PROBE_CANDIDATES
