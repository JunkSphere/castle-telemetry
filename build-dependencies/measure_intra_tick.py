"""Estimate the size of ordered property writes, without modifying a recording.

Python 3.10+, python -m pip install zstandard
python build-dependencies/measure_intra_tick.py
python build-dependencies/measure_intra_tick.py --actors 6 --ticks 1800 --writes 1
python build-dependencies/measure_intra_tick.py path/to/recording.cctlog

--emit-demo prints only synthetic gameplay JSONL for other benchmarks. A real
file is opened read-only and produces only aggregate counts and sizes.
Both variants use classic zstd level 2 for gameplay, even for a Demo input.
Other streams keep their existing size. Snapshot data, timestamps and sequence
numbers stay unchanged. Use --emit-demo --no-writes to generate the matched
snapshot-only workload for a separate test with the recorder's Demo encoder.
"""
import argparse
import json
from pathlib import Path
import random
import re
import struct
import sys
import zlib


def line(**fields):
    return json.dumps(fields, separators=(",", ":")).encode("ascii") + b"\n"


def float_bits(value):
    return struct.unpack("<I", struct.pack("<f", value))[0]


def demo(ticks, actors, writes, multi_page=False):
    """Deterministic recorder-shaped events. The workload is a scenario, not a capture."""
    rnd = random.Random(60209)
    names = ["x", "y", "health", "active", "alive", "health_max", "body_y"]
    yield line(event="session", schema=1, build="analysis-1", intra_tick=True,
               qpc_frequency=10000000, properties=names, all_attributes=True,
               screens=True, hitboxes=True, animation_frames=True, flush_ms=500)
    seq = 0
    values = [[47*i + 0.125, -173.25 - i, 950, True, True, 950, 0.0] for i in range(actors)]
    # DrawNode's first 44 bytes are emitted by draw_hex. Keep most scenery static.
    node = struct.Struct("<HHiHHHH6fI")
    scenery = b"".join(node.pack(0, i+1, i, 1, 1, 0, 3, 1, 1, 0, 0, i*32, -42, 40+i)
                       for i in range(26)).hex()
    # Distinct pages repeat across ticks. Animate one clip per page to avoid
    # making entire display records identical. first counts nodes, not pages.
    pages = []
    if multi_page:
        for kind, count, base in (("display_tree", 4, 0), ("screen_tree", 3, 500)):
            for page in range(count):
                first = 26 * page
                static = b"".join(node.pack(0, base+i+1, i, 1, 1, 0, 3, 1, 1, 0, 0,
                                            i*11, -42-page, base+40+i)
                                  for i in range(first, first+25))
                pages.append((kind, first, int(page == count-1), base+first+26, static))
    for tick in range(1, ticks + 1):
        begin = 9870000000000 + tick * 333333 + rnd.randint(-4000, 4000)

        def event(kind, stamp, flags=0, **fields):
            nonlocal seq
            seq += 1
            return line(event=kind, seq=seq, qpc=stamp, context=10, thread=1204,
                        tick=tick, flags=flags, **fields)

        yield event("tick_begin", begin, root="0x0e003350")
        changes = []
        entities = []
        for i, current in enumerate(values):
            uid = 1021+i
            old = current.copy()
            for j in range(writes):
                k = (0, 1, 6)[j % 3]
                before = current[k]
                current[k] = round(before + rnd.uniform(-3, 3), 5)
                order = len(changes)+1
                changes.append([order, begin+order*41+rnd.randrange(40), uid, names[k],
                                [16, float_bits(before)], [16, float_bits(current[k])]])
            if tick % 37 == i:
                current[2] = max(0, current[2] - 13)
            props = {}
            delta = []
            for j, (name, value) in enumerate(zip(names, current)):
                is_float = isinstance(value, float)
                kind = 16 if is_float else (2 if isinstance(value, bool) else 4)
                bits = float_bits(value) if is_float else int(value)
                props[name] = dict(status="ok", type=kind, raw_bits=f"0x{bits:08x}", value=value)
                if tick == 1 or old[j] != value:
                    delta.append([j+1, 1, kind, bits])
            attrs = dict(count=len(names), changes=delta)
            if tick == 1:
                attrs["reset"] = True
                if i == 0:
                    attrs["names"] = [[j+1, name] for j, name in enumerate(names)]
            entities.append(dict(uid=uid, properties=props, frame=tick % 237+1, frames=237,
                                 body_frame=tick % 12+1, body_frames=12, facing="right",
                                 x_scale=100, y_scale=100, attrs=attrs))
        # within_tick.hpp batches at most 22 changes per detached event.
        for j in range(0, len(changes), 22):
            page = changes[j:j+22]
            yield event("attribute_writes", page[-1][1], changes=page)
        stamp = begin+250000
        for i, actor in enumerate(entities):
            yield event("entity", stamp, flags=int(i == 0), role="enemy" if i else "player",
                        slot=i or 1, object=f"0x{0xe070000+i*512:08x}", allocation_cookie=331+i,
                        **actor)
            x, y = values[i][:2]
            nodes = b"".join(node.pack(int(j != 0), 45+j, j, 1+(tick+j)%12, 12, 0, 3,
                                       1, 1, 0, 0, x if not j else j, y if not j else -j, i*10+j)
                             for j in range(6)).hex()
            yield event("visual_tree", stamp+i, flags=1, uid=actor["uid"], first=0,
                        nodes=nodes, colours="")
        if multi_page:
            for offset, (kind, first, flags, symbol, static) in enumerate(pages):
                clip = node.pack(0, symbol, first+25, 1+(tick+symbol)%16, 16, 0, 3,
                                 1, 1, 0, 0, first*11+(tick%60)/8, -75, 1000+symbol)
                yield event(kind, stamp+100+offset, flags=flags, first=first,
                            nodes=(static+clip).hex(), colours="")
        else:
            yield event("display_tree", stamp+100, flags=1, first=0, nodes=scenery, colours="")
        yield event("tick_end", stamp+800, writes=len(changes), write_flags=0, scene="level1",
                    scene_status="ok", scene_id=8, location="gameplay", world="0x0e007850",
                    players=1, enemies=actors-1, missing_slots=0, skipped_calls=0, begin_qpc=begin,
                    snapshot_qpc=2380, attribute_qpc=910, native_update_counter=tick)


# CCTLOG01/02 frame layout and recorder defaults, see log_sink.cpp.
LIMIT = 1024 * 1024
ARCHIVE_LIMIT = 8 * LIMIT
GROUP_LIMIT = 192 * LIMIT
GROUP_FRAMES = 64
GROUP_COLUMNS = 10
U64 = (1 << 64) - 1
FRAME = struct.Struct("<4IQII")


class Counter:
    def __init__(self, codec):
        self.compressor = codec.ZstdCompressor(level=2)
        self.buf = bytearray()
        self.raw = self.packed = 0

    def append(self, data):
        self.raw += len(data)
        self.buf.extend(data)
        while len(self.buf) >= LIMIT:
            self.flush(LIMIT)

    def flush(self, count=None):
        if self.buf:
            chunk = self.buf[:count]
            self.packed += FRAME.size + min(len(chunk), len(self.compressor.compress(chunk)))
            del self.buf[:count]


def decode_prediction(data, raw):
    """Undo the recorder's frame-local Demo predictions before checking the CRC."""
    source = memoryview(data)
    cursor, tail, distance = 0, len(source), 0
    result = bytearray()

    def read():
        nonlocal cursor
        value = 0
        for shift in (0, 7, 14, 21):
            if cursor == tail:
                break
            byte = source[cursor]
            cursor += 1
            value |= (byte & 127) << shift
            if byte < 128:
                return value
        raise ValueError("Malformed Demo command.")

    while cursor < tail:
        token = read()
        count, kind = divmod(token, 4)
        if not count or len(result) + count > raw or kind == 3:
            raise ValueError("Invalid Demo span.")
        if kind == 0:
            if count > tail - cursor:
                raise ValueError("Short Demo literal.")
            result.extend(source[tail - count:tail])
            tail -= count
        else:
            if kind == 2:
                delta = read()
                if not delta:
                    raise ValueError("Invalid Demo distance delta.")
                distance += (delta + 1) // 2 if delta & 1 else -(delta // 2)
            if not count <= distance <= len(result):
                raise ValueError("Invalid Demo reference.")
            start = len(result) - distance
            result.extend(result[start:start + count])
    if len(result) != raw:
        raise ValueError("Invalid Demo length.")
    return bytes(result)


def varint(data, pos, end):
    value = 0
    for shift in range(0, 64, 7):
        if pos == end:
            break
        byte = data[pos]
        pos += 1
        if (shift == 63 and byte > 1) or (shift and byte == 0):
            break
        value |= (byte & 127) << shift
        if byte < 128:
            return value, pos
    raise ValueError("Invalid frame varint.")


def decode_nodes(parents, literals, refs, masks, patches, raw):
    """Restore codec 4 nodes in block order, including references across pages."""
    count = len(parents) // 2
    if not count or len(parents) % 2 or count > raw // 88 or len(literals) % 42:
        raise ValueError("Invalid node column length.")
    # Each literal stores its middle 38 bytes and a separate 4-byte life value.
    life = len(literals) // 42 * 38
    middle = ref = mask_pos = patch = distance = parent = 0
    nodes = bytearray()
    for index, (delta,) in enumerate(struct.iter_unpack("<H", parents)):
        parent = (parent + delta) & 0xffff
        cmd = 1
        if refs:
            cmd, ref = varint(refs, ref, len(refs))
        if cmd == 1:
            if life + 4 > len(literals):
                raise ValueError("Missing node literal.")
            nodes.extend(struct.pack("<H", parent))
            nodes.extend(literals[middle:middle + 38])
            nodes.extend(literals[life:life + 4])
            middle += 38
            life += 4
            continue
        distance += -(cmd >> 1) if cmd & 1 else cmd >> 1
        if not 1 <= distance <= index:
            raise ValueError("Invalid node reference.")
        start = (index - distance) * 44
        nodes.extend(nodes[start:start + 44])
        struct.pack_into("<H", nodes, index * 44, parent)
        mask, mask_pos = varint(masks, mask_pos, len(masks))
        if mask >= 512 or patch + 4 * mask.bit_count() > len(patches):
            raise ValueError("Invalid node patch.")
        # Patches are ordered by increasing word offset.
        offset = index * 44 + 4
        while mask:
            if mask & 1:
                value = struct.unpack_from("<I", nodes, offset)[0]
                change = struct.unpack_from("<I", patches, patch)[0]
                struct.pack_into("<I", nodes, offset, (value + change) & 0xffffffff)
                patch += 4
            mask >>= 1
            offset += 4
    if life != len(literals) or ref != len(refs) or mask_pos != len(masks) or patch != len(patches):
        raise ValueError("Unused node data.")
    return nodes


def decode_artwork(data, start, raw):
    """Expand the six artwork columns back to codec 3 without parsing the JSON."""
    result = bytearray(data[:start])
    columns = []
    for _ in range(6):
        size, start = varint(data, start, len(data))
        if size > len(data) - start:
            raise ValueError("Truncated artwork column.")
        columns.append(memoryview(data)[start:start + size])
        start += size
    parents, literals, colours, refs, masks, patches = columns
    nodes = decode_nodes(parents, literals, refs, masks, patches, raw)
    node = colour = 0
    markers = re.compile(rb"[\x04\x05]")
    while marker := markers.search(data, start):
        size, end = varint(data, marker.end(), len(data))
        if data[marker.start()] == 4:
            if not 44 <= size <= 28 * 44 or size % 44 or node + size > len(nodes):
                raise ValueError("Invalid node page.")
            key, page = b',"nodes":"', nodes[node:node + size]
            node += size
        else:
            if size > 1024 or colour + size > len(colours):
                raise ValueError("Invalid colour page.")
            key, page = b',"colours":"', colours[colour:colour + size]
            colour += size
        if len(result) + marker.start() - start + len(key) + 2 * size + 1 > raw:
            raise ValueError("Artwork exceeds its declared length.")
        result.extend(data[start:marker.start()])
        result.extend(key)
        result.extend(page.hex().encode("ascii"))
        result.extend(b'"')
        start = end
    if node != len(nodes) or colour != len(colours) or len(result) + len(data) - start > raw:
        raise ValueError("Invalid artwork length or unused artwork data.")
    result.extend(data[start:])
    return result


def decode_counters(data, raw, artwork=False):
    """Restore Studio's codec 3 timing and sequence columns, exactly as recorded."""
    if not 0 < len(data) <= raw <= ARCHIVE_LIMIT:
        raise ValueError("Invalid counter frame size.")
    keys = (b',"qpc":', b',"seq":', b',"tick":')
    mask = (1 << 64) - 1

    # Each column is length-prefixed. A truncated delta must never read
    # bytes from the next column, or from the remaining literal JSON.
    offsets, ends, previous = [], [], [0, 0, 0]
    start = 0
    for _ in keys:
        size, start = varint(data, start, len(data))
        if size > len(data) - start:
            raise ValueError("Truncated counter column.")
        offsets.append(start)
        start += size
        ends.append(start)

    if artwork:
        data = decode_artwork(data, start, raw)
    result = bytearray()
    for marker in re.compile(rb"[\x01-\x03]").finditer(data, start):
        field = data[marker.start()] - 1
        value, offsets[field] = varint(data, offsets[field], ends[field])
        # QPC can go backwards. Signed ZigZag deltas wrap modulo 2^64.
        previous[field] = (previous[field] + ((value >> 1) ^ -(value & 1))) & mask
        literal = keys[field] + str(previous[field]).encode("ascii")
        if len(result) + marker.start() - start + len(literal) > raw:
            raise ValueError("Counter frame exceeds its declared length.")
        result.extend(data[start:marker.start()])
        result.extend(literal)
        start = marker.end()
    if offsets != ends or len(result) + len(data) - start != raw:
        raise ValueError("Invalid counter frame length or unused counter data.")
    result.extend(data[start:])
    return bytes(result)


def append_varint(out, n):
    while n >= 128:
        out.append(128 | (n & 127))
        n >>= 7
    out.append(n)


def restore_qpc(data, limit):
    # Codec 5 stores ZigZag(delta + previous_delta), restarting per member.
    result = bytearray()
    pos = previous = 0
    while pos < len(data):
        code, pos = varint(data, pos, len(data))
        delta = (((code >> 1) ^ -(code & 1)) - previous) & U64
        append_varint(result, ((delta << 1) ^ -(delta >> 63)) & U64)
        if len(result) > limit:
            raise ValueError("Restored QPC column exceeds frame size.")
        previous = delta
    return result


class Column:
    """A bounded cursor over a grouped Demo column or a nested byte slice."""
    def __init__(self, data):
        self.data = memoryview(data)
        self.pos = 0

    def __len__(self):
        return len(self.data) - self.pos

    def read(self, size):
        if size > len(self):
            raise ValueError("Truncated Demo column.")
        self.pos += size
        return self.data[self.pos - size:self.pos]

    def byte(self):
        if self.pos == len(self.data):
            raise ValueError("Missing Demo column byte.")
        self.pos += 1
        return self.data[self.pos - 1]

    def number(self):
        value, self.pos = varint(self.data, self.pos, len(self.data))
        return value

    def u32(self):
        value = self.number()
        if value > 0xffffffff:
            raise ValueError("Invalid 32-bit Demo value.")
        return value

    def delta32(self):
        value = self.u32()
        return ((value >> 1) ^ -(value & 1)) & 0xffffffff

    def column(self):
        return Column(self.read(self.number()))

    def finish(self):
        if len(self):
            raise ValueError("Trailing Demo column bytes.")


def restore_timing(data, limit):
    """Codec 6 timestamps use a move-to-front cache and steps from the peak."""
    source = Column(data)
    tags, low, high, back = (source.column() for _ in range(4))
    source.finish()
    if len(tags) > limit:
        raise ValueError("Too many clock tags.")
    recent = [0] * 16
    result = bytearray()
    peak = 0
    for tag in tags.data:
        if tag < 16:
            stamp = recent[tag]
        elif tag == 16:
            first = low.byte()
            stamp = peak + (first & 127)
            if first >= 128:
                upper = high.number()
                if not upper:
                    raise ValueError("Invalid clock continuation.")
                stamp += upper << 7
            if stamp > U64:
                raise ValueError("Clock step overflow.")
        elif tag == 17:
            stamp = peak - back.number()
            if not 0 <= stamp < peak:
                raise ValueError("Invalid backward clock step.")
        else:
            raise ValueError("Unknown clock tag.")
        index = recent.index(stamp) if stamp in recent else 16
        if index != min(tag, 16):
            raise ValueError("Noncanonical clock reference.")
        delta = (stamp - recent[0]) & U64
        append_varint(result, ((delta << 1) ^ -(delta >> 63)) & U64)
        if len(result) > limit:
            raise ValueError("Restored clock exceeds frame size.")
        recent.pop(min(tag, 15))
        recent.insert(0, stamp)
        peak = max(stamp, peak)
    for column in low, high, back:
        column.finish()
    return result


def restore_ancestry(data, limit):
    """Restore 16-bit parent differences from depths in the current tree."""
    source = Column(data)
    result = bytearray()
    stack = []
    previous = index = 0
    while source:
        token = source.byte()
        index += 1
        if token == 0:
            parent = 0
            index = 1
            stack = [1]
        elif token == 255:
            parent = int.from_bytes(source.read(2), "little")
            if not parent:
                raise ValueError("Invalid escaped parent.")
        elif token <= len(stack):
            parent = stack[token - 1]
            del stack[token:]
            if token < 254 and index <= 65535:
                stack.append(index)
        else:
            raise ValueError("Invalid ancestor depth.")
        if len(result) + 2 > limit:
            raise ValueError("Parent column exceeds frame size.")
        result.extend(struct.pack("<H", (parent - previous) & 0xffff))
        previous = parent
    if len(result) <= len(data):
        raise ValueError("Invalid ancestry column size.")
    return result


def restore_colours(data):
    """An index with its high bit clear owns the next 16-byte colour value."""
    split = size = 0
    while size < len(data):
        size += 1 if data[split] & 128 else 17
        split += 1
    if size != len(data):
        raise ValueError("Invalid split colour length.")
    values = Column(data[split:])
    result = bytearray()
    for index in data[:split]:
        result.append(index)
        if index < 128:
            result.extend(values.read(16))
    return result


def motion_headers(parts, count, paired):
    literals, refs = (Column(parts[i]) for i in (4, 6))
    owners, changes = [], []
    distance = literal_count = 0
    for index in range(count):
        cmd = refs.number() if parts[6] else 1
        if cmd == 1:
            owners.append(literal_count)
            literal_count += 1
        else:
            distance += -(cmd >> 1) if cmd & 1 else cmd >> 1
            if not 1 <= distance <= index:
                raise ValueError("Invalid motion reference.")
            owner = owners[index - distance]
            owners.append(owner)
            changes.append(owner)
    refs.finish()

    middle = literals.read(literal_count * 38)
    result = bytearray(middle)
    keys = []
    previous = 0
    for index in range(literal_count):
        offset = 38 * index
        if paired:
            # Undo prediction on the raw matrix words, preserving all bits.
            for pos in (offset + 14, offset + 22):
                first, delta = struct.unpack_from("<II", middle, pos)
                struct.pack_into("<I", result, pos + 4, (first + delta) & 0xffffffff)
        cookie = 0
        if middle[offset + 12] & 1:
            previous = cookie = (previous + literals.delta32()) & 0xffffffff
        symbol = struct.unpack_from("<H", middle, offset)[0]
        keys.append((symbol, cookie, index))
        result.extend(struct.pack("<I", cookie))
    literals.finish()

    return result, keys, changes


def restore_motion(parts, limit, paired=False):
    """Undo motion.rs's per-drawing sort before ordinary codec 4 decoding."""
    count = len(parts[3]) // 2
    if not count or len(parts[3]) % 2 or count > limit // 88:
        raise ValueError("Invalid motion node count.")
    result, keys, changes = motion_headers(parts, count, paired)
    masks, patches = Column(parts[7]), Column(parts[8])
    # The stable sort preserves time order within a chain of references.
    size = len(result)
    entries = [None] * len(changes)
    for index in sorted(range(len(changes)), key=lambda i: keys[changes[i]]):
        mask = masks.number()
        size += 1 + (mask >= 128) + 4 * mask.bit_count()
        if mask >= 512 or size > limit:
            raise ValueError("Invalid motion mask or expanded length.")
        words = bytearray()
        remaining = mask
        previous_patch = 0
        while remaining:
            bit = remaining & -remaining
            value = patches.delta32()
            if paired and bit in (1 << 4, 1 << 6) and mask & (bit >> 1):
                value = (value + previous_patch) & 0xffffffff
            words.extend(struct.pack("<I", value))
            previous_patch = value
            remaining ^= bit
        entries[index] = mask, words
    masks.finish()
    patches.finish()
    bits, values = bytearray(), bytearray()
    for mask, words in entries:
        append_varint(bits, mask)
        values.extend(words)
    parts[4], parts[7], parts[8] = result, bits, values


def property_bits(token, floating):
    """Recover the exact binary32 or signed integer used by fields.rs."""
    if not floating:
        if re.fullmatch(rb"[+-]?[0-9]+", token):
            value = int(token)
            if -(1 << 31) <= value < (1 << 31):
                return value & 0xffffffff
        raise ValueError("Invalid integer property.")
    # Going through Python's binary64 float can round twice at a midpoint.
    # Work with the exact decimal ratio, bounding powers before forming them.
    match = re.fullmatch(rb"([+-]?)([0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE]([+-]?[0-9]+))?", token)
    if not match:
        raise ValueError("Invalid floating-point property.")
    sign = 0x80000000 if match[1] == b"-" else 0
    integer, _, fraction = match[2].partition(b".")
    digits = int(integer + fraction)
    power = int(match[3] or 0) - len(fraction)
    if not digits or power < -80:  # At most 32 input bytes, below half the smallest subnormal.
        return sign
    if power > 38:
        raise ValueError("Floating-point property out of range.")
    n, d = digits * 10 ** max(power, 0), 10 ** max(-power, 0)
    exponent = n.bit_length() - d.bit_length()
    if (n << max(-exponent, 0)) < (d << max(exponent, 0)):
        exponent -= 1
    exponent = max(-126, exponent)
    d <<= max(exponent - 23, 0)
    significand, remainder = divmod(n << max(23 - exponent, 0), d)
    if remainder * 2 > d or (remainder * 2 == d and significand & 1):
        significand += 1
    bits = ((exponent + 126) << 23) + significand
    if bits >= 0x7f800000:
        raise ValueError("Floating-point property out of range.")
    return sign | bits


def restore_fields(data, limit):
    """Restore the optional counter, property and attribute markers in codec 5 text."""
    keys = (b',"call_id":', b',"parent_call_id":', b',"duration_qpc":',
            b',"native_update_counter":', b',"begin_qpc":', b',"attribute_qpc":', b',"snapshot_qpc":')
    size, start = varint(data, 0, len(data))
    if not len(data) < size <= limit:
        raise ValueError("Invalid field block size.")
    offsets, ends, previous = [], [], [0] * len(keys)
    for _ in keys:
        length, start = varint(data, start, len(data))
        if length > len(data) - start:
            raise ValueError("Truncated field column.")
        offsets.append(start)
        start += length
        ends.append(start)

    markers = re.compile(rb"[\x04\x05\x0e-\x18]")
    result = bytearray()
    while marker := markers.search(data, start):
        code, end = data[marker.start()], marker.end()
        if code in (4, 5):
            # Artwork lengths may themselves contain field marker bytes.
            _, end = varint(data, end, len(data))
            text = data[marker.start():end]
        elif code <= 20:
            i = code - 14
            delta, offsets[i] = varint(data, offsets[i], ends[i])
            previous[i] = (previous[i] + ((delta >> 1) ^ -(delta & 1))) & U64
            text = keys[i] + str(previous[i]).encode("ascii")
        elif code <= 22:
            token, close, _ = bytes(data[end:end + 33]).partition(b"}")
            if not close:
                raise ValueError("Missing property terminator.")
            bits = property_bits(token, code == 21)
            kind = 16 if code == 21 else 4
            text = b'"raw_bits":"0x%08x","status":"ok","type":%d,"value":' % (bits, kind)
        else:
            key, end = varint(data, end, len(data))
            value, end = varint(data, end, len(data))
            if max(key, value) > 0xffffffff:
                raise ValueError("Invalid attribute value.")
            text = b"[%d,1,%d,%d]" % (key, 16 if code == 23 else 4, value)
        if len(result) + marker.start() - start + len(text) > size:
            raise ValueError("Field block exceeds its declared length.")
        result.extend(data[start:marker.start()])
        result.extend(text)
        start = end
    if offsets != ends or len(result) + len(data) - start != size:
        raise ValueError("Invalid field block length or unused field data.")
    result.extend(data[start:])
    return result


def entity_markers(data, pattern, start=0, predicted=False):
    """Skip binary operands that may contain a marker or a newline."""
    while match := pattern.search(data, start):
        tag = data[match.start()]
        start = match.end()
        if tag in (4, 5) or (not predicted and tag in (23, 24)):
            _, start = varint(data, start, len(data))
            if tag >= 23:
                _, start = varint(data, start, len(data))
        else:
            yield match.start(), tag


class RangeDecoder:
    """Decode binary decisions with 16-bit probabilities and an exact final code."""
    def __init__(self, data):
        if len(data) < 4:
            raise ValueError("Short range code.")
        self.data = memoryview(data)
        self.pos = 4
        self.lo = 0
        self.hi = 0xffffffff
        self.code = int.from_bytes(self.data[:4], 'big')

    def bit(self, probability):
        if not 1 <= probability < 65536:
            raise ValueError("Invalid range probability.")
        middle = self.lo + (((self.hi - self.lo) * probability) >> 16)
        bit = int(self.code <= middle)
        if bit:
            self.hi = middle
        else:
            self.lo = middle + 1
        while (self.lo ^ self.hi) < 0x1000000:
            if self.pos == len(self.data):
                raise ValueError("Truncated range code.")
            self.lo = (self.lo << 8) & 0xffffffff
            self.hi = ((self.hi << 8) | 255) & 0xffffffff
            self.code = ((self.code << 8) | self.data[self.pos]) & 0xffffffff
            self.pos += 1
        return bit

    def finish(self):
        if self.pos != len(self.data) or self.code != self.lo:
            raise ValueError("Wrong range terminator.")


class WriteClock:
    """Decode wrapping tick-counter steps with per-attribute bit histories."""
    def __init__(self, data):
        self.decoder = RangeDecoder(data.read(len(data)))
        self.previous = 0
        self.zeros = bytearray(2240 + 65536)
        self.ones = bytearray(2240 + 65536)

    def bit(self, context, key):
        index = 2240 + (((context * 0x9e3779b1 + key * 0x0ab12329) & 0xffffffff) >> 16)
        z, o = self.zeros, self.ones
        prior = (2 * o[key] + 1) * 32768 // (z[key] + o[key] + 1)
        probability = (o[index] * 65536 + 4 * prior) // (z[index] + o[index] + 4)
        value = self.decoder.bit(probability)
        counts = o if value else z
        for i in (key, index):
            counts[i] += 1
            if z[i] + o[i] > 240:
                z[i] >>= 1
                o[i] >>= 1
        return value

    def step(self, order, name):
        context = 100000 + name if order == 1 else name * 256 + self.previous
        self.previous = name
        width = 0
        while self.bit(context, width):
            width += 1
            if width > 64:
                raise ValueError("Invalid write clock width.")
        if not width:
            return 0
        prefix = 1
        for i in range(width - 2, -1, -1):
            key = 128 + min(width, 32) * 64 + (prefix if prefix < 32 else i)
            prefix = prefix * 2 + self.bit(context, key)
        return prefix


def decode_writes(data, limit):
    """Restore the exact write tuples and the bytes between them."""
    source = data if isinstance(data, Column) else Column(data)
    packed = len(source)
    size = source.number()
    coded = size == 0
    if coded:
        size = source.number()
    if not packed < size <= min(limit, 8 * (ARCHIVE_LIMIT + 4)):
        raise ValueError("Invalid attribute write size.")
    columns = [source.column() for _ in range(9)]
    gaps, order, qpc, actor, dictionary, indices, types, old, new = columns
    names = []
    while dictionary:
        n = dictionary.number()
        if not 1 <= n <= 128 or len(names) >= 4096:
            raise ValueError("Invalid attribute name size.")
        names.append(bytes(dictionary.read(n)))
    if not names or not gaps:
        raise ValueError("Missing attribute writes.")

    if coded:
        clock = WriteClock(qpc)
        counts = [0] * len(names)
        ids = Column(indices.data)
        count = 0
        while ids:
            index = ids.number()
            count += 1
            if index >= len(names) or count > size // 23:
                raise ValueError("Invalid attribute name index or write count.")
            counts[index] += 1
        lanes = []
        for length in counts:
            start = new.pos
            for _ in range(length):
                new.u32()
            lanes.append(Column(new.data[start:new.pos]))

    def counter(previous, column):
        code = column.number()
        return (previous + ((code >> 1) ^ -(code & 1))) & U64

    values = [0] * 4096
    used = ordinal = stamp = uid = 0
    result = bytearray()
    while gaps:
        gap = source.read(gaps.number())
        ordinal = counter(ordinal, order)
        uid = counter(uid, actor)
        index = indices.number()
        if index > used or index >= len(names):
            raise ValueError("Invalid attribute name index.")
        if index == used:
            used += 1
        stamp = ((stamp + clock.step(ordinal, index)) & U64) if coded else counter(stamp, qpc)
        kind_before, kind_after = types.u32(), types.u32()
        slot = (uid * 0x9e3779b1 + index) & 4095
        before = (values[slot] + old.delta32()) & 0xffffffff
        after = (before + (lanes[index] if coded else new).delta32()) & 0xffffffff
        values[slot] = after
        item = b'[%d,%d,%d,"%s",[%d,%d],[%d,%d]]' % (
            ordinal, stamp, uid, names[index], kind_before, before, kind_after, after)
        if len(result) + len(gap) + len(item) > size:
            raise ValueError("Oversized attribute writes.")
        result.extend(gap)
        result.extend(item)
    if coded:
        clock.decoder.finish()
        for lane in lanes:
            lane.finish()
    if len(result) + len(source) != size or used != len(names) or any(columns):
        raise ValueError("Wrong attribute write length or unused data.")
    result.extend(source.read(len(source)))
    return Column(result)


def entity_values(source, size, predicted=False, writes=False):
    tags = (6, 7, 8, 11, 12, 25, 26, 27, 28, 29, 30)
    keys = (b',"frame":', b',"inner_frame":', b',"body_frame":', b',"child_frame":',
            b',"display_depth":', b',"slot":', b',"uid":', b',"allocation_cookie":',
            b',"body_offset_x":', b',"body_offset_y":', b'\x15')
    count = 18 if writes else 16 if predicted else len(tags)
    columns = [source.column() for _ in range(count)]
    codes = source.read(len(source))
    markers = re.compile(rb"[\x04-\x08\x0a-\x0c\x17-\x1f]" if writes
                         else rb"[\x04-\x08\x0a-\x0c\x17-\x1e]")
    integers = [0] * 8
    decimals = [[0] * 256 for _ in range(4)]
    positions = [0] * 4
    attributes = [0] * 512

    def restore(history, slot, column):
        history[slot] = (history[slot] + column.delta32()) & 0xffffffff
        return history[slot]

    result = bytearray()
    start = 0
    for pos, tag in entity_markers(codes, markers, predicted=predicted):
        if tag == 10:
            positions = [0] * 4
            continue
        if tag in (23, 24):
            key = columns[14].u32()
            raw = restore(attributes, key % 512, columns[15])
            replacement = bytearray([tag])
            append_varint(replacement, key)
            append_varint(replacement, raw)
        elif tag < 28:
            index = tags.index(tag)
            number = (restore(integers, index, columns[index]) if predicted
                      else columns[index].u32())
            replacement = keys[index] + str(number).encode("ascii")
        else:
            # Keep signed zero and every trailing fractional digit.
            kind = tag - 28
            index = 16 if tag == 31 else 8 + kind * (2 if predicted else 1)
            flags = columns[index].byte()
            scale = flags & 127
            if scale > 9:
                raise ValueError("Invalid entity precision.")
            if predicted:
                magnitude = restore(decimals[kind], positions[kind], columns[index + 1])
                positions[kind] = (positions[kind] + 1) % 256
            else:
                magnitude = int.from_bytes(columns[index].read(4), "little")
            value = str(magnitude).zfill(scale + 1).encode("ascii")
            if scale:
                value = value[:-scale] + b"." + value[-scale:]
            if flags & 128:
                value = b"-" + value
            if tag == 31:
                bits = property_bits(value, True)
                replacement = b'"status":"ok","type":16,"raw_bits":"0x%08x","value":%s' % (bits, value)
            else:
                replacement = keys[8 + kind] + value
        if len(result) + pos - start + len(replacement) > size:
            raise ValueError("Expanded entity values exceed declared size.")
        result.extend(codes[start:pos])
        result.extend(replacement)
        start = pos + 1
    if len(result) + len(codes) - start != size or any(columns):
        raise ValueError("Incorrect entity length or unused values.")
    result.extend(codes[start:])
    return Column(result)


def restore_entities(data, limit):
    """Merge the per-entity lines and unchanged gaps in their original order."""
    source = Column(data)
    size = source.number()
    predicted = size == 0
    if predicted:
        size = source.number()
    writes = size == 0
    if writes:
        size = source.number()
    if not len(data) < size <= min(limit, 8 * (ARCHIVE_LIMIT + 4)):
        raise ValueError("Invalid entity block size.")
    gaps, order, lengths, rest = (source.column() for _ in range(4))
    if writes:
        rest = decode_writes(rest, size)
    sizes = []
    total = 0
    while lengths:
        n = lengths.number()
        total += n
        if not n or total + len(rest) > size or len(sizes) >= 65536:
            raise ValueError("Invalid entity lane size.")
        sizes.append(n)
    if not sizes:
        raise ValueError("No entity lanes.")
    rows = entity_values(source, total, predicted, writes)
    lanes = [Column(rows.read(n)) for n in sizes]
    previous = [None] * len(lanes)
    lines = re.compile(rb"[\x04\x05\x17\x18\n]")
    result = bytearray()
    while order:
        gap = rest.read(gaps.number())
        index, repeat = divmod(order.number(), 2)
        if index >= len(lanes):
            raise ValueError("Invalid entity lane.")
        if not repeat:
            lane = lanes[index]
            end = next(entity_markers(lane.data, lines, lane.pos), None)
            if end is None:
                raise ValueError("Missing entity newline.")
            previous[index] = lane.read(end[0] + 1 - lane.pos)
        row = previous[index]
        if row is None or len(result) + len(gap) + len(row) > size:
            raise ValueError("Invalid or oversized entity row.")
        result.extend(gap)
        result.extend(row)
    if len(result) + len(rest) != size or gaps or any(lanes):
        raise ValueError("Incorrect entity block length or unused entity data.")
    result.extend(rest.read(len(rest)))
    return result


def member_text(source, rows, chunks):
    """Hold only one decoded chunk of up to eight text slices at a time."""
    if not chunks:
        for sizes, _, _ in rows:
            yield source.read(sizes[-1])
        return
    for start in range(0, len(rows), 8):
        sizes = [row[0][-1] for row in rows[start:start + 8]]
        n, encoded = divmod(source.number(), 2)
        item = source.read(n)
        if start + 8 >= len(rows):
            source.finish()
        if encoded:
            item = restore_entities(item, sum(sizes) + 4 * len(sizes))
        text = Column(item)
        parts = []
        for size in sizes:
            if text.number() != size:
                raise ValueError("Incorrect grouped text length.")
            parts.append(text.read(size))
        text.finish()
        yield from parts
        del parts, text, item


def decode_qpc_column(data, rows):
    """Restore all first forward-step bytes in one range-coded clock group."""
    from array import array
    from bisect import bisect_right

    total = sum(sizes[0] for sizes, _, _ in rows)
    if not 2 <= len(rows) <= GROUP_FRAMES or not len(data) < total <= GROUP_LIMIT:
        raise ValueError("Invalid clock group size.")
    source = Column(data)
    parts = []
    for sizes, _, flags in rows:
        if not flags & 1 or not 4 <= sizes[0] <= ARCHIVE_LIMIT:
            raise ValueError("Invalid clock group member.")
        start = len(source)
        tags, high, back = (source.read(source.number()) for _ in range(3))
        if any(tag > 17 for tag in tags):
            raise ValueError("Unknown clock tag.")
        count = sum(tag == 16 for tag in tags)
        width = max(1, (count.bit_length() + 6) // 7)
        if start - len(source) + width + count != sizes[0]:
            raise ValueError("Incorrect restored clock member size.")
        parts.append((tags, high, back, count))
    decoder = RangeDecoder(source.read(len(source)))
    counts = array("H", [0]) * (2842 * 256)
    ones = array("H", [0]) * (2842 * 256)
    previous = 0
    edges = (4, 10, 14, 17, 21, 28, 39, 62, 128)
    categories = {16: 0, 0: 1, 1: 2, 17: 3}
    result = bytearray()
    for tags, high, back, count in parts:
        append_varint(result, len(tags))
        result.extend(tags)
        append_varint(result, count)
        padded = b"\xff" * 4 + bytes(tags) + b"\xff" * 4
        for i, tag in enumerate(tags, 4):
            if tag != 16:
                continue
            nearest = 5 * categories.get(padded[i - 1], 4) + categories.get(padded[i + 1], 4)
            mask = 0
            for j in range(1, 5):
                mask = 4 * mask + 2 * (padded[i - j] != 16) + (padded[i + j] != 16)
            bucket = bisect_right(edges, previous)
            bases = (0, (1 + nearest) * 256, (26 + mask) * 256, (282 + 10 * mask + bucket) * 256)
            node = 1
            for _ in range(8):
                p = 32768
                for base, weight in zip(bases, (1, 4, 4, 8)):
                    slot = base + node
                    p = (ones[slot] * 65536 + weight * p) // (counts[slot] + weight)
                bit = decoder.bit(max(1, p))
                for base in bases:
                    slot = base + node
                    ones[slot] += bit
                    counts[slot] += 1
                    if counts[slot] == 4096:
                        counts[slot] //= 2
                        ones[slot] //= 2
                node = node * 2 + bit
            previous = node & 255
            result.append(previous)
        for col in (high, back):
            append_varint(result, len(col))
            result.extend(col)
    decoder.finish()
    return result


def art_links(data, commands):
    packed = Column(data)
    src = packed.column()
    if not packed or any(packed.read(len(packed))):
        raise ValueError("Invalid drawing correction padding.")
    codes = Column(commands)
    limit = ARCHIVE_LIMIT // 88
    if not codes or len(codes) > limit * 3:
        raise ValueError("Missing or oversized drawing references.")
    links = []
    distance = 0
    while codes:
        if len(links) >= limit:
            raise ValueError("Too many drawing references.")
        code = codes.number()
        if code == 1:
            links.append(None)
        else:
            distance += -(code >> 1) if code & 1 else code >> 1
            if not 1 <= distance <= len(links):
                raise ValueError("Invalid drawing reference.")
            links.append(len(links) - distance)
    return src, links


def art_depths(data, commands):
    """Flag 64 stores literal depths and corrections to previous drawings."""
    src, links = art_links(data, commands)

    def depth():
        d = src.byte()
        return b'\xff' + bytes(src.read(2)) if d == 255 else bytes([d])

    values = [depth() if link is None else None for link in links]
    changed = [i for i, link in enumerate(links) if link is not None]
    pos = 0
    while src:
        pos += src.number()
        if pos >= len(changed):
            raise ValueError("Invalid drawing depth gap.")
        values[changed[pos]] = depth()
        pos += 1
    result = bytearray()
    for i, link in enumerate(links):
        if values[i] is None:
            if values[link][0] == 255:
                raise ValueError("Repeated explicit drawing parent.")
            values[i] = values[link]
        result.extend(values[i])
    if len(result) != len(data):
        raise ValueError("Incorrect drawing depth length.")
    return result


def art_tints(data, commands, text, fields):
    """Flag 128 restores the raw colour pages, including unavailable samples."""
    src, links = art_links(data, commands)
    body = Column(text)
    if fields:
        body.number()
        for _ in range(7):
            body.column()
    pages = []
    prefix = count = 0
    pattern = re.compile(rb"[\x04\x05\x17\x18]" if fields else rb"[\x04\x05]")
    while (match := pattern.search(body.data, body.pos)) is not None:
        body.pos = match.end()
        marker = body.data[body.pos - 1]
        n = body.number()
        if marker == 4:
            if not n or n % 44 or n > 44 * 28:
                raise ValueError("Invalid drawing page.")
            count += n // 44
            if count > len(links):
                raise ValueError("Extra drawing nodes.")
            pages.append([n // 44, None])
        elif marker == 5:
            if n > 1024:
                raise ValueError("Invalid colour page.")
            if not pages:
                prefix += n
            elif pages[-1][1] is None:
                pages[-1][1] = n
            else:
                raise ValueError("Extra drawing colour page.")
        else:
            body.number()
    if count != len(links):
        raise ValueError("Missing drawing nodes.")
    result = bytearray(src.read(prefix))
    values = [None] * count
    pos = 0
    while src:
        gap, status = divmod(src.number(), 3)
        pos += gap
        if pos >= count:
            raise ValueError("Invalid colour reference gap.")
        values[pos] = bytes(src.read(16)) if status == 1 else status
        pos += 1
    at = 0
    for n, size in pages:
        start = len(result)
        for index in range(n):
            if values[at] is None:
                previous = links[at]
                values[at] = 0 if previous is None else values[previous]
            tint = values[at]
            at += 1
            if tint == 2:
                result.append(index | 128)
            elif tint:
                result.append(index)
                result.extend(tint)
        if len(result) - start != (size or 0):
            raise ValueError("Incorrect colour page length.")
    if len(result) != len(data):
        raise ValueError("Incorrect drawing colour length.")
    return result


def restore_transposed_text(data, rows, limit):
    """Undo the stable grouping of like columns across eight-member chunks."""
    source = Column(data)
    expected = source.number()
    writes = source.byte()
    if not 0 < expected <= limit or writes > 1:
        raise ValueError("Invalid transposed text header.")
    count = (len(rows) + 7) // 8
    sizes = []
    for k in range(count):
        size = source.number()
        rest = source.number() if writes else 0
        group = rows[k * 8:k * 8 + 8]
        if (not 0 < size <= sum(r[0][-1] + 4 for r in group)
                or (writes and not 0 < rest < size)):
            raise ValueError("Invalid transposed chunk length.")
        sizes.append((size, rest))

    # A normal item has twenty length-prefixed columns and its code tail.
    # With writes, nine write columns and a literal tail replace the fourth
    # column, and two more decimal columns precede the item code tail.
    columns = [[source.read(source.number()) for _ in sizes]
               for _ in range(32 if writes else 21)]
    source.finish()

    def append(out, part):
        append_varint(out, len(part))
        out.extend(part)

    output = bytearray()
    for (size, rest_size), parts in zip(sizes, zip(*columns)):
        item = bytearray(2 if writes else 1)
        append_varint(item, size)
        for part in parts[:3]:
            append(item, part)
        if writes:
            rest = bytearray(1)
            append_varint(rest, rest_size)
            for part in parts[3:12]:
                append(rest, part)
            rest.extend(parts[12])
            if len(rest) >= rest_size:
                raise ValueError("Oversized transposed writes.")
            append(item, rest)
            del rest
        for part in parts[(13 if writes else 3):-1]:
            append(item, part)
        item.extend(parts[-1])
        if len(item) >= size or len(output) + len(item) >= expected:
            raise ValueError("Oversized transposed text item.")
        append_varint(output, 2 * len(item) + 1)
        output.extend(item)
        del item
    if len(output) != expected:
        raise ValueError("Incorrect transposed text length.")
    return output


def restore_references(data, lengths):
    """Group mode 8 compresses runs and reversals in drawing references."""
    size = sum(lengths)
    if not len(data) < size <= GROUP_LIMIT:
        raise ValueError("Invalid packed drawing reference size.")
    src = Column(data)
    out = bytearray()
    for n in lengths:
        if n > ARCHIVE_LIMIT:
            raise ValueError("Oversized drawing reference member.")
        end = len(out) + n
        previous = 0
        while len(out) < end:
            count, tag = divmod(src.number(), 4)
            if tag < 2:
                if count >= end - len(out):
                    raise ValueError("Invalid drawing reference run.")
                out.extend(bytes([tag]) * (count + 1))
            elif tag == 2:
                code = count + 1 if count else previous ^ 1
                if not 2 <= code <= 2 * (ARCHIVE_LIMIT // 88):
                    raise ValueError("Invalid drawing reference step.")
                append_varint(out, code)
                previous = code
            else:
                raise ValueError("Unknown drawing reference tag.")
        if len(out) != end:
            raise ValueError("Incorrect drawing reference length.")
    src.finish()
    return out




def group_sections(data, count, codec, encoding):
    """Decode the bounded directory before allocating any of the ten columns."""
    pos = 0
    reader = codec.ZstdDecompressor(max_window_size=GROUP_LIMIT)

    def section(limit):
        nonlocal pos
        if pos + 4 > len(data):
            raise ValueError("Missing grouped section length.")
        n = struct.unpack_from("<I", data, pos)[0]
        pos += 4
        if not n or n > len(data) - pos:
            raise ValueError("Truncated grouped section.")
        packed = memoryview(data)[pos:pos + n]
        pos += n
        if packed[:4] != b"\x28\xb5\x2f\xfd":
            raise ValueError("Expected a standard Zstd section.")
        info = codec.get_frame_parameters(packed)
        if not 0 <= info.content_size <= limit or info.window_size > GROUP_LIMIT:
            raise ValueError("Grouped section exceeds its size limit.")
        if not info.content_size:
            # One-shot decompression can skip trailing data for an empty frame.
            obj = reader.decompressobj()
            if obj.decompress(packed) or not obj.eof or obj.unused_data:
                raise ValueError("Invalid empty grouped section.")
            return b""
        return reader.decompress(packed, max_output_size=limit, allow_extra_data=False)

    header = count + 1 if encoding == 6 else 0
    directory = Column(section(GROUP_FRAMES * GROUP_COLUMNS * 4 + header))
    modes = directory.byte() if header else 0
    chunks = modes & 1
    flags = directory.read(count) if header else bytes(count)
    if (modes > 15 or (modes & 4 and not chunks)
            or any((flag & 64 and not flag & 2) or (flag & 8 and not flag & 4) for flag in flags)):
        raise ValueError("Unknown Demo group option.")
    rows = []
    totals = [0] * GROUP_COLUMNS
    for flag in flags:
        sizes = [directory.number() for _ in totals]
        sizes[-1], fields = divmod(sizes[-1], 2)
        if sum(sizes) > ARCHIVE_LIMIT:
            raise ValueError("Oversized grouped member.")
        rows.append((sizes, fields, flag))
        totals = [a + b for a, b in zip(totals, sizes)]
    if directory or sum(totals) > GROUP_LIMIT:
        raise ValueError("Invalid group directory or expanded size.")
    columns = []
    for i, total in enumerate(totals):
        column = section(total)
        if i == 0 and modes & 2:
            column = decode_qpc_column(column, rows)
        if i == 6 and modes & 8:
            column = restore_references(column, [sizes[6] for sizes, _, _ in rows])
        if i == GROUP_COLUMNS - 1 and modes & 4:
            column = restore_transposed_text(column, rows, total)
        if len(column) != total and not (chunks and i == GROUP_COLUMNS - 1):
            raise ValueError("Grouped column length mismatch.")
        columns.append(Column(column))
    if pos != len(data):
        raise ValueError("Trailing data in grouped payload.")
    texts = member_text(columns.pop(), rows, chunks)
    return rows, columns, texts


def member_columns(columns, rows):
    """Restore flag 32 within each aligned eight-member motion chunk."""
    for first in range(0, len(rows), 8):
        chunk = rows[first:first + 8]
        if not any(flag & 32 for _, _, flag in chunk):
            for sizes, _, _ in chunk:
                yield [col.read(n) for col, n in zip(columns, sizes[:-1])]
            continue
        required = 32 | 8 | 4
        if len(chunk) < 2 or any(flag & required != required for _, _, flag in chunk):
            raise ValueError("Incomplete motion chunk.")
        masks, patches = (Column(columns[j].read(sum(sizes[j] for sizes, _, _ in chunk)))
                          for j in (7, 8))
        members, lanes = [], []
        for member, (sizes, _, _) in enumerate(chunk):
            parts = [bytearray() if j in (7, 8) else col.read(sizes[j])
                     for j, col in enumerate(columns)]
            members.append(parts)
            if len(parts[6]) > 3 * (ARCHIVE_LIMIT // 88):
                raise ValueError("Excess motion chunk references.")
            count = sum(byte < 128 for byte in parts[6])
            if not 1 <= count <= ARCHIVE_LIMIT // 88:
                raise ValueError("Invalid motion chunk node count.")
            _, keys, changes = motion_headers(parts, count, False)
            if not changes:
                raise ValueError("Missing motion chunk changes.")
            lengths = [0] * len(keys)
            for owner in changes:
                lengths[owner] += 1
            for (symbol, cookie, ordinal), n in zip(keys, lengths):
                if n:
                    lanes.append((symbol, cookie, member, ordinal, n))

        # Filtering the global order by member preserves its local sort.
        lanes.sort()
        for _, _, member, _, n in lanes:
            bits, words = masks.pos, patches.pos
            for _ in range(n):
                mask = masks.number()
                if mask >= 512:
                    raise ValueError("Invalid motion chunk mask.")
                for _ in range(mask.bit_count()):
                    patches.u32()
            members[member][7].extend(masks.data[bits:masks.pos])
            members[member][8].extend(patches.data[words:patches.pos])
        masks.finish()
        patches.finish()
        for parts, (sizes, _, _) in zip(members, chunk):
            if len(parts[7]) != sizes[7] or len(parts[8]) != sizes[8]:
                raise ValueError("Inconsistent motion chunk member sizes.")
        yield from members


def group_frames(source, codec, seq, first, raw, crc, group_codec):
    """Read one contiguous codec 5 or 6 group and check each restored member."""
    if len(first) < 3 or first[0] or not 2 <= first[1] <= GROUP_FRAMES:
        raise ValueError("Invalid group start.")
    count = first[1]
    packed = bytearray(first[2:])
    members = [(raw, len(first), crc)]
    for index in range(1, count):
        header = source.read(FRAME.size)
        if len(header) != FRAME.size:
            raise ValueError("Truncated grouped frame header.")
        stream, encoding, raw, stored, number, crc, pad = FRAME.unpack(header)
        if (stream != 1 or encoding != group_codec or pad or number != seq + index
                or not 0 < raw <= ARCHIVE_LIMIT or not 3 <= stored <= LIMIT + 65536):
            raise ValueError("Invalid grouped frame header.")
        packet = source.read(stored)
        if len(packet) != stored or packet[:2] != bytes((index, count)):
            raise ValueError("Truncated or out-of-order grouped frame.")
        packed.extend(packet[2:])
        members.append((raw, stored, crc))

    rows, columns, texts = group_sections(packed, count, codec, group_codec)
    del packed
    parts_iter = member_columns(columns, rows)
    for (raw, stored, crc), (_, fields, flags), text, parts in zip(
            members, rows, texts, parts_iter, strict=True):
        parts[0] = restore_timing(parts[0], raw) if flags & 1 else restore_qpc(parts[0], raw)
        if flags & 64:
            parts[3] = art_depths(parts[3], parts[6])
        if flags & 2:
            parts[3] = restore_ancestry(parts[3], 2 * (raw // 88))
        if flags & 4:
            restore_motion(parts, raw, paired=bool(flags & 8))
        if flags & 128:
            parts[5] = art_tints(parts[5], parts[6], text, fields)
        elif flags & 16:
            parts[5] = restore_colours(parts[5])
        frame = bytearray()
        for part in parts:
            append_varint(frame, len(part))
            if len(frame) + len(part) > raw:
                raise ValueError("Grouped member exceeds its declared size.")
            frame.extend(part)
        if fields:
            text = restore_fields(text, raw - len(frame))
        if len(frame) + len(text) > raw:
            raise ValueError("Grouped text exceeds its declared size.")
        frame.extend(text)
        data = decode_counters(frame, raw, artwork=True)
        if zlib.crc32(data) != crc:
            raise ValueError("Grouped frame checksum mismatch.")
        yield 1, data, stored


def decode_rng_columns(data, raw):
    """Decode one self-contained codec 7 frame including all residuals."""
    if len(data) != raw or not 128 <= raw <= LIMIT:
        raise ValueError("Invalid RNG column frame size.")
    count, prefix = divmod(raw, 128)
    kinds = struct.unpack_from(f"<{count}I", data, prefix)
    if any(not 1 <= k <= 9 for k in kinds):
        raise ValueError("Unknown RNG column kind.")
    lanes = {}
    position = prefix + 4 * count
    for k in sorted(set(kinds)):
        n = kinds.count(k)
        cols = []
        for j in range(32):
            if j == 8:
                cols.append((k,) * n)
            else:
                cols.append(struct.unpack_from(f"<{n}I", data, position))
                position += 4 * n
        lanes[k] = zip(*cols)

    mask = 0xffffffff
    previous = [[0] * 32 for _ in range(10)]
    words, index, draw = [0] * 624, 0, 0
    output = bytearray(data[:prefix])
    for k in kinds:
        delta = next(lanes[k])
        base = previous[k].copy()
        base[:4] = previous[0][:4]
        base[8] = 0
        row = [(d + b) & mask for d, b in zip(delta, base)]
        start = row[12]
        if k == 1:
            index = start if start <= 625 else 0
        elif k == 2 and start < 624:
            for j in range(min(19, 624 - start)):
                value = (delta[13+j] + words[start+j]) & mask
                row[13+j] = words[start+j] = value
        elif k == 4 or (k == 3 and index == 625):
            words[0] = start if k == 4 else 4357
            for j in range(1, 624):
                words[j] = (words[j-1] * 69069) & mask
            index = 624
        if k == 3:
            if index == 624:
                for j in range(624):
                    y = (words[j] & 0x80000000) | (words[(j+1) % 624] & 0x7fffffff)
                    words[j] = words[(j+397) % 624] ^ (y >> 1) ^ (0x9908b0df if y & 1 else 0)
                index = 0
            value = words[index]
            index += 1
            value ^= value >> 11
            value ^= (value << 7) & 0x9d2c5680
            value ^= (value << 15) & 0xefc60000
            row[12] = draw = (delta[12] + (value ^ (value >> 18))) & mask
        elif k == 5:
            result = (draw & row[26]) % row[20] if row[20] else 0
            row[18] = (delta[18] + result) & mask
        output.extend(struct.pack("<32I", *row))
        previous[0] = previous[k] = row
    return bytes(output)


def frames(source, codec):
    # Yield data one frame at a time. Neither recording contents nor its name
    # appears in the output, even when validation fails.
    header = source.read(16)
    if header not in (struct.pack("<8sII", b"CCTLOG01", 1, 16), struct.pack("<8sII", b"CCTLOG02", 2, 16)):
        raise ValueError("Expected a complete CCTLOG01 or CCTLOG02 file.")
    decoder = codec.ZstdDecompressor(max_window_size=4096)
    archive = codec.ZstdDecompressor(max_window_size=ARCHIVE_LIMIT)
    sequence = 0
    while True:
        h = source.read(FRAME.size)
        if len(h) != FRAME.size:
            raise ValueError("Recording is incomplete.")
        stream, encoding, raw, stored, seq, crc, pad = FRAME.unpack(h)
        sequence += 1
        if pad or seq != sequence:
            raise ValueError("Invalid frame sequence.")
        if stream == 0:
            if encoding or raw or stored or crc or source.read(1):
                raise ValueError("Invalid final frame.")
            return
        limit = ARCHIVE_LIMIT if encoding in (3, 4, 5, 6) else LIMIT
        valid_codec = (encoding <= 1 or (stream == 1 and encoding <= 6)
                       or (stream == 2 and encoding == 7))
        if (stream > header[8]+1 or not valid_codec or not 0 < raw <= limit
                or not 0 < stored <= LIMIT+65536):
            raise ValueError("Unsupported frame format or size.")
        data = source.read(stored)
        if len(data) != stored:
            raise ValueError("Truncated frame.")
        if encoding in (5, 6):
            yield from group_frames(source, codec, sequence, data, raw, crc, encoding)
            sequence += data[1] - 1
            continue
        if encoding:
            size = codec.frame_content_size(data)
            if size not in (-1, codec.CONTENTSIZE_UNKNOWN) and not 0 < size <= raw:
                raise ValueError("Invalid zstd frame size.")
            reader = archive if encoding in (3, 4) else decoder
            data = reader.decompress(data, max_output_size=raw, allow_extra_data=False)
            if encoding == 7:
                data = decode_rng_columns(data, raw)
            elif encoding == 2:
                data = decode_prediction(data, raw)
            elif encoding in (3, 4):
                data = decode_counters(data, raw, artwork=encoding == 4)
        if len(data) != raw or zlib.crc32(data) != crc:
            raise ValueError("Frame length or checksum mismatch.")
        yield stream, data, stored


def demo_frames(args):
    # The recorder flushes after the session header and approximately twice
    # a second. Use 15 ticks between flushes for a nominal 30 Hz recording.
    group = bytearray()
    for row in demo(args.ticks, args.actors, args.writes, args.multi_page):
        group.extend(row)
        if (row.startswith(b'{"event":"session",') or
                (row.startswith(b'{"event":"tick_end",') and json.loads(row)["tick"] % 15 == 0)):
            yield 1, bytes(group), 0
            group.clear()
    if group:
        yield 1, bytes(group), 0


def snapshot_only(record, original):
    # Only touch top-level counters added by worker.cpp. Check the transformation
    # against the parsed record so a matching nested field can't skew the result.
    kind = record["event"]
    if kind == "attribute_writes":
        return b""
    if kind == "session":
        if record.get("intra_tick") is not True:
            raise ValueError("Use a recording made with intra_tick=1. Missing writes cannot be reconstructed.")
        if record.get("paranoid"):
            raise ValueError("VM audit mode forces intra_tick=1. Use a standard recording.")
        expected = dict(record, intra_tick=False)
        changed = re.sub(rb'("intra_tick"\s*:\s*)true', rb'\1false', original, count=1)
    elif kind == "tick_end":
        expected = {k: v for k, v in record.items() if k not in ("writes", "write_flags")}
        changed = re.sub(rb',\s*"(?:writes|write_flags)"\s*:\s*[0-9]+', b"", original)
    else:
        return original
    if json.loads(changed) != expected:
        raise ValueError("Unrecognised session or tick metadata.")
    return changed


def compare(chunks, codec):
    on, off = Counter(codec), Counter(codec)
    carry = b""
    writes = ticks = other = 0
    session = False
    for stream, data, stored in chunks:
        if stream != 1:
            other += FRAME.size + stored
            continue
        lines = (carry + data).split(b"\n")
        carry = lines.pop()
        if len(carry) > 2 * LIMIT:
            raise ValueError("Unexpectedly long JSON line.")
        for data_line in lines:
            record = json.loads(data_line)
            if not isinstance(record, dict) or "event" not in record:
                raise ValueError("Invalid event.")
            kind = record["event"]
            original = data_line + b"\n"
            on.append(original)
            off.append(snapshot_only(record, original))
            if kind == "session":
                session = True
            elif kind == "attribute_writes":
                if not isinstance(record.get("changes"), list):
                    raise ValueError("Unrecognised attribute_writes format.")
                writes += len(record["changes"])
            elif kind == "tick_end":
                ticks += 1
        # Short frames indicate writer flushes. Do not pad the smaller variant
        # or force an extra flush at each 1 MiB boundary in the larger one.
        if not carry and len(data) != LIMIT:
            on.flush()
            off.flush()
    if carry or not session or not ticks:
        raise ValueError("Expected a complete recording with gameplay ticks.")
    on.flush()
    off.flush()
    return ticks, writes, on, off, other


def measure(args, parser):
    try:
        import zstandard as codec
    except ImportError:
        parser.error("Install the measurement dependency with python -m pip install zstandard")
    try:
        if args.recording:
            with args.recording.open("rb") as source:
                results = compare(frames(source, codec), codec)
            print("Local recording. Only aggregate counts are displayed.")
        else:
            results = compare(demo_frames(args), codec)
            print(f"Synthetic scenario: actors={args.actors}, writes per actor per tick={args.writes}.")
    except OSError:
        parser.error("Could not read the local recording.")
    except (codec.ZstdError, json.JSONDecodeError, UnicodeError, RecursionError):
        parser.error("Unsupported or corrupt compressed or JSON data.")
    except ValueError as exc:
        parser.error(str(exc))
    ticks, writes, on, off, other = results
    print(f"{ticks} ticks, {writes} ordered changes. Classic zstd {'.'.join(map(str, codec.ZSTD_VERSION))}, level 2.")
    print("Bytes                                off           on        extra    change")
    shared = 16 + FRAME.size + other
    for label, a, b in [
        ("Gameplay raw", off.raw, on.raw),
        ("Gameplay packed + headers", off.packed, on.packed),
        ("CCTLOG incl. other streams", off.packed + shared, on.packed + shared),
    ]:
        print(f"{label:<27}{a:>13}{b:>13}{b-a:>13}{(b-a)/a:>+9.2%}")
    print("This estimates the storage effect of removing write records, not CPU cost or live performance.")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("recording", type=Path, nargs="?")
    parser.add_argument("--ticks", type=int, default=1800, help="Synthetic tick count")
    parser.add_argument("--actors", type=int, default=12, help="Synthetic actor count")
    parser.add_argument("--writes", type=int, default=3, help="Property changes per actor and tick")
    parser.add_argument("--multi-page", action="store_true", help="Include four level pages and three HUD pages per synthetic tick")
    parser.add_argument("--emit-demo", action="store_true", help="Print synthetic JSONL instead of measurements")
    parser.add_argument("--no-writes", action="store_true", help="Strip the trace from --emit-demo, preserving snapshots")
    args = parser.parse_args()
    if args.no_writes and not args.emit_demo:
        parser.error("--no-writes requires --emit-demo")
    if args.ticks < 1 or not 1 <= args.actors <= 64 or not 0 <= args.writes <= 64:
        parser.error("Choose a positive tick count, 1–64 actors and 0–64 writes.")
    if args.emit_demo:
        if args.recording:
            parser.error("--emit-demo does not accept a recording")
        rows = demo(args.ticks, args.actors, args.writes, args.multi_page)
        if args.no_writes:
            rows = (snapshot_only(json.loads(row), row) for row in rows)
        sys.stdout.buffer.writelines(rows)
        return
    measure(args, parser)


if __name__ == "__main__":
    main()
