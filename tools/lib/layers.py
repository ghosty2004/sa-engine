"""The crate layers of ADR-003 §3.4, lowest first. A crate may depend only on crates of a lower layer
(`tools/verify/crate_layers.py` checks it in the writer gate; `tools/gen/bindings.py` places bindings with it).

The order is the one the code has (measured 2026-11-14): `sa-pop` sits below `sa-veh` / `sa-cam` / `sa-render`
(they call its car-control and population code), `sa-anim` / `sa-input` beside `sa-stream`.
"""

LAYERS = [
    # leaves: no engine dependency
    ['sa-macros', 'sa-math', 'sa-image', 'sa-platform', 'sa-oracle-format', 'sa-types', 'sa-net',
     'sa-launcher', 'sa-udp-proxy'],
    # interfaces in the game's value types: the mod API's definition, the SA:MP game adapter's traits
    ['sa-mod-api'],
    # sa-mod: the mod SDK (MOD-2), linked by mods, not by the game
    ['sa-core', 'sa-mod'],
    # sa-access: the game's state read and changed from outside the ports (mod host, SA:MP adapter)
    ['sa-rwcore', 'sa-stream', 'sa-input', 'sa-anim', 'sa-testkit', 'sa-access'],
    ['sa-world'],
    ['sa-pop'],
    ['sa-ped', 'sa-veh', 'sa-cam', 'sa-ai', 'sa-weapon', 'sa-render'],
    ['sa-script', 'sa-hud', 'sa-audio'],
    # the SA:MP glue, the registry of every port
    ['sa-ports', 'sa-mod-host'],
    ['sa-rw-wgpu', 'sa-hook'],
    ['sa-game', 'sa-oracle'],
    # tools over the finished engine: sa-pack (the engine and a game folder in one executable, sa-platform's pack format)
    ['sa-pack'],
]
RANK = {c: i for i, layer in enumerate(LAYERS) for c in layer}


def rank(crate):
    return RANK.get(crate)


def may_depend(crate, dep):
    """True when `crate` may depend on `dep` (a lower layer)."""
    a, b = RANK.get(crate), RANK.get(dep)
    return a is not None and b is not None and b < a
