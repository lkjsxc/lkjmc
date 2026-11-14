"""Sparse voxel canvas with vanilla-equivalent shape resolution and structure export.

Block states are written as ``name[key=value,...]`` without the ``minecraft:``
namespace. Structure placement does not run neighbour updates, so stair shapes
and fence/wall/pane connections are resolved here exactly as the game would
resolve them on the next update; nothing changes when a player later touches a
neighbour.
"""
from . import nbt

DIRS = {'north': (0, -1), 'south': (0, 1), 'west': (-1, 0), 'east': (1, 0)}
OPPOSITE = {'north': 'south', 'south': 'north', 'west': 'east', 'east': 'west'}
CCW = {'north': 'west', 'west': 'south', 'south': 'east', 'east': 'north'}

# Blocks that are not full collision cubes (or are see-through) for connection
# and cover rules. Anything else is treated as a full sturdy cube.
NON_FULL_SUFFIX = ('_stairs', '_slab', '_wall', '_fence', '_fence_gate', '_pane', '_trapdoor', '_door',
                   '_carpet', '_button', '_pressure_plate', '_sign', '_banner', '_candle', 'candle', '_sapling',
                   '_tulip', '_orchid', '_bush', '_rod', 'lantern', 'chain', 'torch', '_roots', 'lectern',
                   'lily_pad', 'campfire', 'flower_pot', '_lichen', '_dripstone', 'bars', '_propagule')
PLANTS = {'short_grass', 'tall_grass', 'fern', 'large_fern', 'dandelion', 'poppy', 'blue_orchid', 'allium',
          'azure_bluet', 'oxeye_daisy', 'cornflower', 'lily_of_the_valley', 'lilac', 'rose_bush', 'peony',
          'sunflower', 'pink_petals', 'sweet_berry_bush', 'dead_bush', 'hanging_roots', 'moss_carpet',
          'spore_blossom', 'glow_lichen', 'pointed_dripstone', 'lily_pad', 'seagrass', 'water', 'torchflower'}
TRANSPARENT_FULL_SUFFIX = ('_leaves', 'glass', 'copper_grate', 'ice')


def parse(state):
    if '[' not in state: return state, {}
    name, rest = state[:-1].split('[', 1)
    return name, dict(part.split('=', 1) for part in rest.split(',')) if rest else {}


def fmt(name, props):
    if not props: return name
    return name + '[' + ','.join(f'{k}={props[k]}' for k in sorted(props)) + ']'


FULL_EXCEPTIONS = {'sea_lantern', 'jack_o_lantern'}


def is_full(state):
    if state is None: return False
    name = parse(state)[0]
    if name in FULL_EXCEPTIONS: return True
    if name in PLANTS or name.startswith('potted_') or name in ('azalea', 'flowering_azalea'): return False
    return not name.endswith(NON_FULL_SUFFIX)


def is_opaque_full(state):
    return is_full(state) and not parse(state)[0].endswith(TRANSPARENT_FULL_SUFFIX)


def kind(state):
    name = parse(state)[0] if state else ''
    if name.endswith('_fence'): return 'fence'
    if name.endswith('_fence_gate'): return 'gate'
    if name.endswith('_wall') and not name.endswith(('_sign', '_banner')): return 'wall'
    if name.endswith('_pane') or name.endswith('_bars'): return 'pane'
    if name.endswith('_stairs'): return 'stairs'
    return None


class Canvas:
    def __init__(self):
        self.blocks = {}
        self.entities = []

    def set(self, x, y, z, state):
        if state is None or state == 'air': self.blocks.pop((x, y, z), None)
        else: self.blocks[(x, y, z)] = state

    def get(self, x, y, z):
        return self.blocks.get((x, y, z))

    def fill(self, x0, y0, z0, x1, y1, z1, state):
        for x in range(min(x0, x1), max(x0, x1) + 1):
            for y in range(min(y0, y1), max(y0, y1) + 1):
                for z in range(min(z0, z1), max(z0, z1) + 1):
                    self.set(x, y, z, state)

    def plant2(self, x, y, z, name):
        """Two-block-tall plant with explicit halves."""
        self.set(x, y, z, f'{name}[half=lower]')
        self.set(x, y + 1, z, f'{name}[half=upper]')

    # --- shape resolution -------------------------------------------------
    def _connects(self, k, x, y, z, side):
        dx, dz = DIRS[side]
        other = self.get(x + dx, y, z + dz)
        if other is None: return False
        ok = kind(other)
        if k == 'fence':
            if ok == 'fence': return parse(other)[0].startswith('nether_brick') == parse(self.get(x, y, z))[0].startswith('nether_brick')
            if ok == 'gate': return True
        elif k == 'wall':
            if ok in ('wall', 'pane', 'gate'): return True
        elif k == 'pane':
            if ok in ('pane', 'wall'): return True
        return is_full(other)

    def resolve(self):
        changed = {}
        for (x, y, z), state in self.blocks.items():
            k = kind(state)
            if k in ('fence', 'pane'):
                name, props = parse(state)
                for side in DIRS: props[side] = 'true' if self._connects(k, x, y, z, side) else 'false'
                changed[(x, y, z)] = fmt(name, props)
        self.blocks.update(changed)
        changed = {}
        for (x, y, z), state in self.blocks.items():
            if kind(state) != 'wall': continue
            name, props = parse(state)
            above = self.get(x, y + 1, z)
            for side in DIRS:
                if not self._connects('wall', x, y, z, side): props[side] = 'none'; continue
                tall = is_full(above)
                if kind(above) == 'wall':
                    dx, dz = DIRS[side]
                    tall = self._connects('wall', x, y + 1, z, side)
                props[side] = 'tall' if tall else 'low'
            n, s, e, w = (props[d] == 'none' for d in ('north', 'south', 'east', 'west'))
            corner_or_end = (n and s and e and w) or n != s or e != w
            tall_straight = (props['north'] == 'tall' and props['south'] == 'tall') or (props['east'] == 'tall' and props['west'] == 'tall')
            above_name = parse(above)[0] if above else ''
            post_override = above_name.endswith(('lantern', 'torch', '_sign', '_banner', 'end_rod', 'chain', 'candle', '_pressure_plate'))
            props['up'] = 'true' if corner_or_end or (not tall_straight and (post_override or is_full(above))) else 'false'
            changed[(x, y, z)] = fmt(name, props)
        self.blocks.update(changed)
        changed = {}
        for (x, y, z), state in self.blocks.items():
            if kind(state) == 'stairs':
                changed[(x, y, z)] = self._stair_shape(x, y, z, state)
        self.blocks.update(changed)
        changed = {}
        for (x, y, z), state in self.blocks.items():
            name, props = parse(state)
            if name in ('grass_block', 'dirt_path', 'podzol'):
                above = self.get(x, y + 1, z)
                if above is not None and (is_opaque_full(above) or parse(above)[0].endswith(('_slab', '_stairs'))):
                    changed[(x, y, z)] = 'dirt' if name != 'podzol' else 'coarse_dirt'
            elif name.endswith('_leaves'):
                props['persistent'] = 'true'
                props.pop('distance', None)
                changed[(x, y, z)] = fmt(name, props)
        self.blocks.update(changed)

    def _stair_shape(self, x, y, z, state):
        name, props = parse(state)
        facing, half = props['facing'], props.get('half', 'bottom')

        def stairs_at(direction):
            dx, dz = DIRS[direction]
            other = self.get(x + dx, y, z + dz)
            if kind(other) != 'stairs': return None
            p = parse(other)[1]
            return p if p.get('half', 'bottom') == half else None

        def can_take(direction):
            dx, dz = DIRS[direction]
            other = self.get(x + dx, y, z + dz)
            if kind(other) != 'stairs': return True
            p = parse(other)[1]
            return p['facing'] != facing or p.get('half', 'bottom') != half

        shape = 'straight'
        front = stairs_at(facing)
        if front and DIRS[front['facing']][0] * DIRS[facing][0] + DIRS[front['facing']][1] * DIRS[facing][1] == 0 and can_take(OPPOSITE[front['facing']]):
            shape = 'outer_left' if front['facing'] == CCW[facing] else 'outer_right'
        else:
            back = stairs_at(OPPOSITE[facing])
            if back and DIRS[back['facing']][0] * DIRS[facing][0] + DIRS[back['facing']][1] * DIRS[facing][1] == 0 and can_take(back['facing']):
                shape = 'inner_left' if back['facing'] == CCW[facing] else 'inner_right'
        props['shape'] = shape
        props.setdefault('half', 'bottom')
        return fmt(name, props)

    # --- export -----------------------------------------------------------
    def bounds(self):
        xs, ys, zs = zip(*self.blocks)
        return (min(xs), min(ys), min(zs)), (max(xs), max(ys), max(zs))

    def to_structure(self, data_version):
        """Return (gzip bytes, origin, size, palette size) of a vanilla structure template."""
        (x0, y0, z0), (x1, y1, z1) = self.bounds()
        states = sorted(set(self.blocks.values()))
        index = {s: i for i, s in enumerate(states)}
        palette = []
        for s in states:
            name, props = parse(s)
            entry = {'Name': nbt.String('minecraft:' + name)}
            if props: entry['Properties'] = nbt.Compound({k: nbt.String(props[k]) for k in sorted(props)})
            palette.append(entry)
        # Full cubes first, then attached/partial blocks, each bottom-up, as vanilla orders templates.
        order = sorted(self.blocks.items(), key=lambda item: (not is_full(item[1]), item[0][1], item[0][2], item[0][0]))
        blocks = [{'pos': nbt.IntList([x - x0, y - y0, z - z0]), 'state': nbt.Int(index[s])} for (x, y, z), s in order]
        root = nbt.Compound({
            'DataVersion': nbt.Int(data_version),
            'blocks': nbt.CompoundList(blocks),
            'entities': nbt.CompoundList([
                {'pos': nbt.DoubleList((x-x0, y-y0, z-z0)),
                 'blockPos': nbt.IntList((int(x//1)-x0, int(y//1)-y0, int(z//1)-z0)),
                 'nbt': nbt.Compound({'id': nbt.String(entity)})}
                for x,y,z,entity in self.entities
            ]),
            'palette': nbt.CompoundList(palette),
            'size': nbt.IntList([x1 - x0 + 1, y1 - y0 + 1, z1 - z0 + 1]),
        })
        return nbt.gzip_bytes(nbt.dumps(root)), (x0, y0, z0), (x1 - x0 + 1, y1 - y0 + 1, z1 - z0 + 1), len(states)
