"""Three Gardens: a compact, bounded arrival commons and three directory gates."""


def build(c):
    # A continuous foundation makes the garden safe even beyond its paths.
    for x in range(-38, 39):
        for z in range(-38, 39):
            c.set(x, 63, z, 'dirt')
            c.set(x, 64, z, 'grass_block')
            # Central court and three broad, uninterrupted paths.
            court = max(abs(x), abs(z)) <= 10
            path = (abs(x) <= 3 and -33 <= z <= 1) or (abs(z) <= 3 and 0 <= abs(x) <= 33)
            if court or path:
                material = 'stone_bricks' if (court and max(abs(x), abs(z)) in (9, 10)) else 'smooth_stone'
                if path and not court and (abs(x) == 3 or abs(z) == 3): material = 'stone_bricks'
                c.set(x, 64, z, material)
    # Continuous tall boundary, with cap and regularly spaced piers.
    for x in range(-38, 39):
        for z in range(-38, 39):
            if max(abs(x), abs(z)) != 38: continue
            c.fill(x, 65, z, x, 67, z, 'stone_bricks')
            c.set(x, 68, z, 'stone_brick_slab[type=top]')
            if (x in (-38, 38) and z % 8 == 0) or (z in (-38, 38) and x % 8 == 0):
                c.fill(x, 65, z, x, 69, z, 'polished_andesite')
                c.set(x, 70, z, 'lantern')

    # Arrival pavilion: an open, layered roof with a lit ceiling and four columns.
    for x in (-6, 6):
        for z in (-6, 6):
            c.set(x, 65, z, 'polished_andesite')
            c.fill(x, 66, z, x, 70, z, 'stripped_spruce_log')
            c.set(x, 71, z, 'stone_bricks')
            inner_z = z + (1 if z < 0 else -1)
            c.set(x, 70, inner_z, 'iron_chain[axis=y]')
            c.set(x, 69, inner_z, 'lantern[hanging=true]')
    for x in range(-7, 8):
        for z in range(-7, 8):
            r = max(abs(x), abs(z))
            if r <= 7:
                y = 71 + (7 - r) // 2
                c.set(x, y, z, 'spruce_planks' if r < 6 else 'spruce_slab[type=bottom]')
    # Ceiling ribs and a luminous center make the underside worth looking at.
    for i in range(-5, 6):
        c.set(i, 71, 0, 'stripped_spruce_log[axis=x]')
        c.set(0, 71, i, 'stripped_spruce_log[axis=z]')
    c.set(0, 71, 0, 'sea_lantern')
    for x, z in ((-3, 0), (3, 0), (0, -3), (0, 3)):
        c.set(x, 70, z, 'lantern[hanging=true]')
    for x in range(-4, 5):
        for z in range(-4, 5):
            if max(abs(x), abs(z)) == 4: c.set(x, 64, z, 'polished_andesite')
    c.set(0, 64, 0, 'chiseled_stone_bricks')

    # Gates share massing but have unique silhouettes and accent colors.
    # Local coordinates: u across the gate, v along the outward axis.
    def gate(direction, accent, label):
        def at(u, y, v, block):
            if direction == 'north': x, z = u, -v
            elif direction == 'east': x, z = v, u
            else: x, z = -v, -u
            c.set(x, y, z, block)
        # Broad, recessed portal with layered piers and a shallow pitched roof.
        for u in range(-7, 8):
            for v in range(26, 31):
                at(u, 64, v, 'stone_bricks' if abs(u) == 7 else 'smooth_stone')
        for u in (-6, -5, 5, 6):
            for v in (27, 29):
                for y in range(65, 72): at(u, y, v, 'stripped_spruce_log' if abs(u) == 5 else 'polished_andesite')
        for u in range(-6, 7):
            for v in range(27, 30):
                at(u, 72, v, 'spruce_planks')
                at(u, 73, v, 'spruce_planks')
                if abs(u) <= 4: at(u, 74, v, 'spruce_planks')
                if abs(u) <= 2: at(u, 75, v, 'spruce_slab[type=bottom]')
        # Low wings anchor the portal, with a planted ledge behind each side.
        for u in list(range(-10, -6)) + list(range(7, 11)):
            for v in (28, 29):
                for y in (65, 66): at(u, y, v, 'stone_bricks')
                at(u, 67, v, 'stone_brick_slab[type=bottom]')
            for v in (30, 31): at(u, 65, v, 'oak_leaves[persistent=true]')
        for u in range(-4, 5): at(u, 71, 27, accent)
        for u in (-4, 4):
            at(u, 69, 27, 'iron_chain[axis=y]')
            at(u, 70, 27, 'iron_chain[axis=y]')
            at(u, 68, 27, 'lantern[hanging=true]')
            at(u, 64, 24, accent)
        # Directory plinth, off-center so the gateway remains walkable.
        for u in (-3, -2):
            at(u, 65, 24, 'polished_andesite')
            at(u, 66, 24, accent)
        at(-3, 67, 24, 'lantern')
        # Signature crest makes each category identifiable at a distance.
        if label == 'grove':
            for u in (-2, -1, 0, 1, 2): at(u, 76, 28, 'moss_block')
            at(0, 77, 28, 'flowering_azalea_leaves[persistent=true]')
        elif label == 'workshop':
            for u in (-2, 0, 2):
                at(u, 76, 28, 'oxidized_copper')
                at(u, 77, 28, 'lightning_rod[facing=up]')
        else:
            for u in (-2, 0, 2):
                at(u, 76, 28, 'quartz_block')
                at(u, 77, 28, 'ochre_froglight[axis=y]')
    gate('north', 'moss_block', 'grove')
    gate('east', 'oxidized_copper', 'workshop')
    gate('west', 'yellow_terracotta', 'arcade')

    # Small, deliberately placed plantings frame views without hiding the gates.
    def tree(x, z, leaves):
        c.fill(x, 65, z, x, 69, z, 'spruce_log')
        for y, radius in ((68, 2), (69, 2), (70, 1), (71, 1)):
            for dx in range(-radius, radius + 1):
                for dz in range(-radius, radius + 1):
                    if abs(dx) + abs(dz) <= radius + 1 and not (dx == dz == 0 and y <= 69):
                        c.set(x + dx, y, z + dz, leaves + '[persistent=true]')
    for x, z in [(-22,-19),(22,-19),(-29,13),(29,13),(-17,27),(17,27),(-31,-31),(31,-31),(-27,25),(27,25),(-15,19),(15,19)]:
        tree(x, z, 'spruce_leaves' if abs(x) > 25 else 'oak_leaves')
    for x, z in [(-14,-12),(14,-12),(-12,14),(12,14),(-24,-8),(24,-8),(-8,-24),(8,-24),(-22,22),(22,22),(-30,18),(30,18),(-10,29),(10,29),(-20,-28),(20,-28)]:
        c.set(x, 65, z, 'flowering_azalea')
        c.set(x+1, 65, z, 'fern')
        c.set(x, 65, z+1, 'cornflower')
    # Ground lanterns illuminate routes without entities or redstone.
    for x,z in [(-4,-15),(4,-15),(-4,-22),(4,-22),(-15,-4),(-15,4),(-22,-4),(-22,4),(15,-4),(15,4),(22,-4),(22,4),(-9,9),(9,9)]:
        c.set(x, 65, z, 'polished_andesite')
        c.set(x, 66, z, 'lantern')
    return {
        'spawn': {'x': 0.5, 'y': 65.0, 'z': 0.5, 'yaw': 180.0, 'pitch': 0.0},
        'directory_hooks': {
            'survival': {'block': [-3, 66, -24], 'standing': [-3.5, 65, -22.5]},
            'modded': {'block': [24, 66, -3], 'standing': [22.5, 65, -3.5]},
            'creative': {'block': [-24, 66, 3], 'standing': [-22.5, 65, 3.5]},
        },
        'region': {'min': [-38, 63, -38], 'max': [38, 78, 38]},
        'world': {'name': 'lobby', 'biome': 'minecraft:plains', 'gamerules': {'minecraft:advance_weather': 'false'}},
    }
