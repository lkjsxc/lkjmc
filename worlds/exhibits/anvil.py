"""Read trial Anvil blocks without changing source files (nbtlib 2.0.4, NumPy 2.5.4)."""
import io, zlib
from pathlib import Path
from functools import lru_cache
import nbtlib as n
import numpy as np

def unpack(state):
    palette = state['palette']
    bits = max(4, (len(palette)-1).bit_length())
    per = 64 // bits
    if 'data' not in state:
        return np.zeros(4096, dtype=np.uint16)
    words = np.asarray(state['data'], dtype=np.int64).view(np.uint64)
    indices = np.arange(4096)
    return ((words[indices // per] >> ((indices % per)*bits).astype(np.uint64)) & ((1 << bits)-1)).astype(np.uint16)


def state_name(entry):
    name = str(entry['Name'])
    props = entry.get('Properties', {})
    return name + ('[' + ','.join(f'{k}={v}' for k, v in sorted(props.items())) + ']' if props else '')




def region_dir(world):
    world = Path(world)
    modern = world / 'dimensions/minecraft/overworld/region'
    return modern if modern.exists() else world / 'region'




class Reader:
    def __init__(self, world):
        self.directory = region_dir(world)

    @lru_cache(maxsize=2)
    def raw_region(self, rx, rz):
        return (self.directory/f'r.{rx}.{rz}.mca').read_bytes()

    @lru_cache(maxsize=128)
    def column_chunk(self, cx, cz):
        raw = self.raw_region(cx//32,cz//32)
        idx = (cz%32)*32+cx%32
        offset = int.from_bytes(raw[idx*4:idx*4+3],'big')*4096
        if not offset:
            return {}
        size = int.from_bytes(raw[offset:offset+4],'big')
        if raw[offset+4] != 2:
            raise ValueError('Unsupported chunk compression')
        root = n.File.parse(io.BytesIO(zlib.decompress(raw[offset+5:offset+4+size])))
        return {int(s['Y']): (unpack(s['block_states']), [state_name(p) for p in s['block_states']['palette']])
                for s in root['sections'] if 'block_states' in s}

    def block(self, x, y, z):
        section = self.column_chunk(x//16,z//16).get(y//16)
        if section is None:
            return 'minecraft:air'
        arr, palette = section
        return palette[arr[(y%16)*256+(z%16)*16+x%16]]

    def ground(self, x, z):
        for y in range(319,-64,-1):
            name = self.block(x,y,z)
            base = name.split('[',1)[0]
            if base not in ('minecraft:air','minecraft:cave_air','minecraft:void_air') and not any(t in name for t in ('leaves','_log','_wood','vine','grass[','fern','flower','snow[','water','lava','chain','lantern')):
                return y
        raise ValueError('No standable block')
