"""Minimal deterministic NBT (big-endian, Java Edition) writer and reader.

Only the tag types used by vanilla structure templates and region chunks are
supported. Python values are mapped explicitly through the tag helpers so the
output never depends on type inference.
"""
import gzip
import io
import struct
import zlib

END, BYTE, SHORT, INT, LONG, FLOAT, DOUBLE, BYTE_ARRAY, STRING, LIST, COMPOUND, INT_ARRAY, LONG_ARRAY = range(13)


class Tag:
    __slots__ = ('kind', 'value', 'item')

    def __init__(self, kind, value, item=None):
        self.kind, self.value, self.item = kind, value, item


def Int(v): return Tag(INT, int(v))
def Double(v): return Tag(DOUBLE, float(v))
def DoubleList(values): return Tag(LIST, [Double(v) for v in values], DOUBLE)
def String(v): return Tag(STRING, str(v))
def Compound(d): return Tag(COMPOUND, d)
def IntList(values): return Tag(LIST, [Int(v) for v in values], INT)
def CompoundList(values): return Tag(LIST, [Compound(v) for v in values], COMPOUND)


def _write(out, tag):
    k, v = tag.kind, tag.value
    if k == BYTE: out.write(struct.pack('>b', v))
    elif k == SHORT: out.write(struct.pack('>h', v))
    elif k == INT: out.write(struct.pack('>i', v))
    elif k == LONG: out.write(struct.pack('>q', v))
    elif k == FLOAT: out.write(struct.pack('>f', v))
    elif k == DOUBLE: out.write(struct.pack('>d', v))
    elif k == STRING:
        data = v.encode('utf-8')
        out.write(struct.pack('>H', len(data)) + data)
    elif k == LIST:
        item = tag.item if v else (tag.item or END)
        out.write(struct.pack('>bi', item, len(v)))
        for child in v:
            assert child.kind == item
            _write(out, child)
    elif k == COMPOUND:
        # Insertion order is the caller's responsibility; generators sort keys.
        for name, child in v.items():
            data = name.encode('utf-8')
            out.write(struct.pack('>bH', child.kind, len(data)) + data)
            _write(out, child)
        out.write(b'\x00')
    elif k == INT_ARRAY: out.write(struct.pack('>i', len(v)) + struct.pack('>%di' % len(v), *v))
    elif k == LONG_ARRAY: out.write(struct.pack('>i', len(v)) + struct.pack('>%dq' % len(v), *v))
    elif k == BYTE_ARRAY: out.write(struct.pack('>i', len(v)) + bytes(v))
    else: raise ValueError(k)


def dumps(root, name=''):
    out = io.BytesIO()
    data = name.encode('utf-8')
    out.write(struct.pack('>bH', COMPOUND, len(data)) + data)
    _write(out, root)
    return out.getvalue()


def gzip_bytes(raw):
    """Gzip with a fixed header (mtime 0, no file name) for reproducible output."""
    out = io.BytesIO()
    with gzip.GzipFile(fileobj=out, mode='wb', compresslevel=9, mtime=0, filename='') as f:
        f.write(raw)
    return out.getvalue()


def _read(buf, pos, kind):
    if kind == BYTE: return struct.unpack_from('>b', buf, pos)[0], pos + 1
    if kind == SHORT: return struct.unpack_from('>h', buf, pos)[0], pos + 2
    if kind == INT: return struct.unpack_from('>i', buf, pos)[0], pos + 4
    if kind == LONG: return struct.unpack_from('>q', buf, pos)[0], pos + 8
    if kind == FLOAT: return struct.unpack_from('>f', buf, pos)[0], pos + 4
    if kind == DOUBLE: return struct.unpack_from('>d', buf, pos)[0], pos + 8
    if kind == STRING:
        n = struct.unpack_from('>H', buf, pos)[0]
        return buf[pos + 2:pos + 2 + n].decode('utf-8', 'replace'), pos + 2 + n
    if kind == BYTE_ARRAY:
        n = struct.unpack_from('>i', buf, pos)[0]
        return bytes(buf[pos + 4:pos + 4 + n]), pos + 4 + n
    if kind == INT_ARRAY:
        n = struct.unpack_from('>i', buf, pos)[0]
        return list(struct.unpack_from('>%di' % n, buf, pos + 4)), pos + 4 + 4 * n
    if kind == LONG_ARRAY:
        n = struct.unpack_from('>i', buf, pos)[0]
        return list(struct.unpack_from('>%dq' % n, buf, pos + 4)), pos + 4 + 8 * n
    if kind == LIST:
        item, n = struct.unpack_from('>bi', buf, pos)
        pos += 5
        values = []
        for _ in range(n):
            value, pos = _read(buf, pos, item)
            values.append(value)
        return values, pos
    if kind == COMPOUND:
        values = {}
        while True:
            child = buf[pos]
            pos += 1
            if child == END: return values, pos
            n = struct.unpack_from('>H', buf, pos)[0]
            name = buf[pos + 2:pos + 2 + n].decode('utf-8', 'replace')
            values[name], pos = _read(buf, pos + 2 + n, child)
    raise ValueError(kind)


def loads(raw):
    """Parse an uncompressed NBT document into plain Python values."""
    if raw[0] != COMPOUND: raise ValueError('root is not a compound')
    n = struct.unpack_from('>H', raw, 1)[0]
    value, _ = _read(raw, 3 + n, COMPOUND)
    return value


def load_gzip(data): return loads(gzip.decompress(data))
def load_zlib(data): return loads(zlib.decompress(data))
