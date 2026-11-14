"""Approximate walkability: flood-fill positions a survival-physics player can reach.

The model is conservative for safety: a player can step or jump up 1.25 blocks,
needs 1.8 blocks of headroom, and walking off an edge drops to the highest
collision surface below. Fences and walls are 1.5 tall. Reaching a column with
nothing beneath it is a void exposure; positions that cannot walk back to
spawn are traps. Exposures require an external rescue hook; traps fail the check. Water is treated as passable (swimming up is always possible
in these shallow pools, which the model does not otherwise credit).
"""
from collections import deque

from .canvas import parse

JUMP = 1.25
HEAD = 1.8
NO_COLLISION_SUFFIX = ('_sign', '_banner', '_carpet_none', '_pressure_plate', '_button')
NO_COLLISION = {'short_grass', 'tall_grass', 'fern', 'large_fern', 'dandelion', 'poppy', 'blue_orchid', 'allium',
                'azure_bluet', 'oxeye_daisy', 'cornflower', 'lily_of_the_valley', 'lilac', 'rose_bush', 'peony',
                'sunflower', 'pink_petals', 'hanging_roots', 'spore_blossom', 'glow_lichen', 'water', 'torchflower',
                'red_tulip', 'orange_tulip', 'white_tulip', 'pink_tulip', 'seagrass', 'dead_bush', 'light'}


def collision(state):
    """Return (bottom, top) offsets of the block's collision box, or None."""
    name, props = parse(state)
    if name in NO_COLLISION or name.endswith(NO_COLLISION_SUFFIX) or name.endswith('_sapling'): return None
    if name.endswith('_carpet'): return (0.0, 0.0625)
    if name == 'lily_pad': return (0.0, 0.09375)
    if name.endswith('_slab'):
        return {'bottom': (0.0, 0.5), 'top': (0.5, 1.0)}.get(props.get('type', 'bottom'), (0.0, 1.0))
    if name.endswith(('_fence', '_wall', '_fence_gate')): return (0.0, 1.5)
    if name.endswith('_trapdoor'):
        if props.get('open') == 'true': return (0.0, 1.0)
        return (0.0, 0.1875) if props.get('half', 'bottom') == 'bottom' else (0.8125, 1.0)
    if name in ('lantern', 'soul_lantern', 'copper_lantern') or name.endswith('_lantern') and 'sea' not in name and 'jack' not in name:
        return (0.0, 0.5625) if props.get('hanging') != 'true' else (0.0625, 0.625)
    if name.startswith('potted_') or name == 'flower_pot': return (0.0, 0.375)
    if name.endswith('candle'): return (0.0, 0.375)
    if name == 'lectern': return (0.0, 0.875)
    if name in ('dirt_path', 'farmland'): return (0.0, 0.9375)
    if name.endswith('campfire'): return (0.0, 0.4375)
    return (0.0, 1.0)


def _columns(canvas):
    raw = {}
    for (x, y, z), state in canvas.blocks.items():
        box = collision(state)
        if box: raw.setdefault((x, z), []).append((y + box[0], y + box[1]))
    columns = {}
    for key, spans in raw.items():
        spans.sort()
        merged = [list(spans[0])]
        for lo, hi in spans[1:]:
            if lo <= merged[-1][1] + 1e-9: merged[-1][1] = max(merged[-1][1], hi)
            else: merged.append([lo, hi])
        columns[key] = [tuple(s) for s in merged]
    return columns


def _free(spans, a, b):
    for lo, hi in spans:
        if lo < b - 1e-9 and hi > a + 1e-9: return False
    return True


def _surfaces(spans):
    return [hi for i, (lo, hi) in enumerate(spans) if i + 1 == len(spans) or spans[i + 1][0] - hi >= HEAD - 1e-9]


def check(canvas, spawn, region, fall_protection=None, directory_hooks=None):
    columns = _columns(canvas)
    sx, sz = int(spawn['x'] // 1), int(spawn['z'] // 1)
    start_spans = columns.get((sx, sz), [])
    below = [hi for hi in _surfaces(start_spans) if hi <= spawn['y'] + 1e-9]
    if not below: return {'ok': False, 'error': 'spawn has no floor'}
    start = (sx, sz, max(below))

    def moves(node):
        x, z, y = node
        here = columns.get((x, z), [])
        for dx, dz in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            nx, nz = x + dx, z + dz
            spans = columns.get((nx, nz), [])
            for top in _surfaces(spans):
                if y + 1e-9 < top <= y + JUMP + 1e-9 and _free(here, y, top + HEAD) and _free(spans, top, top + HEAD):
                    yield (nx, nz, top)
            if _free(spans, y, y + HEAD):
                landing = [hi for lo, hi in spans if hi <= y + 1e-9]
                yield (nx, nz, max(landing)) if landing else (nx, nz, None)

    seen, void, queue = {start}, set(), deque([start])
    edges = {}
    while queue:
        node = queue.popleft()
        for nxt in moves(node):
            if nxt[2] is None: void.add(node[:2]); continue
            edges.setdefault(nxt, set()).add(node)
            if nxt not in seen:
                seen.add(nxt)
                queue.append(nxt)
    back, queue = {start}, deque([start])
    while queue:
        node = queue.popleft()
        for prev in edges.get(node, ()):
            if prev not in back:
                back.add(prev)
                queue.append(prev)
    # Leaps: a running jump carries a player up to four blocks. From any reachable
    # surface, a straight line that clears every obstacle at apex height and ends
    # over a column with nothing to land on is a void exposure.
    leaps = set()
    for x, z, y in seen:
        apex = y + JUMP
        for dx, dz in ((1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)):
            for step in range(1, 5):
                spans = columns.get((x + dx * step, z + dz * step), [])
                if not _free(spans, apex, apex + HEAD): break
                if not any(hi <= apex + 1e-9 for lo, hi in spans):
                    leaps.add((x, z))
                    break
    (x0, y0, z0), (x1, y1, z1) = region['min'], region['max']
    outside = [n for n in seen if not (x0 <= n[0] <= x1 and z0 <= n[1] <= z1 and y0 <= n[2] <= y1)]
    traps = sorted(seen - back)
    hook_errors = []
    for name, hook in (directory_hooks or {}).items():
        x, y, z = hook['block']
        if (canvas.get(x, y, z) or '').split('[')[0] != 'lectern':
            hook_errors.append(name + ': missing lectern')
        x, y, z = hook['standing']
        if (int(x // 1), int(z // 1), float(y)) not in seen:
            hook_errors.append(name + ': approach is not reachable')
    report = {
        'ok': not outside and not traps and not hook_errors and (not void and not leaps or bool(fall_protection and fall_protection.get('required') and fall_protection.get('destination') == 'spawn' and region['min'][1] <= fall_protection.get('rescue_below_y', 1000) < spawn['y'])),
        'requires_fall_protection': bool(void or leaps),
        'hook_errors': hook_errors,
        'reachable_positions': len(seen),
        'void_exposures': len(void),
        'leap_exposures': len(leaps),
        'traps': len(traps),
        'outside_region': len(outside),
        'reachable_y': [min(n[2] for n in seen), max(n[2] for n in seen)],
    }
    if void: report['void_examples'] = sorted(void)[:8]
    if leaps: report['leap_examples'] = sorted(leaps)[:8]
    if traps: report['trap_examples'] = [list(t) for t in traps[:8]]
    return report
