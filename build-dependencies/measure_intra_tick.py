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


def group_sections(data, count, codec):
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

    directory = section(GROUP_FRAMES * GROUP_COLUMNS * 4)
    cursor = 0
    rows = []
    totals = [0] * GROUP_COLUMNS
    for _ in range(count):
        sizes = []
        for _ in totals:
            n, cursor = varint(directory, cursor, len(directory))
            sizes.append(n)
        sizes[-1], fields = divmod(sizes[-1], 2)
        if sum(sizes) > ARCHIVE_LIMIT:
            raise ValueError("Oversized grouped member.")
        rows.append((sizes, fields))
        totals = [a + b for a, b in zip(totals, sizes)]
    if cursor != len(directory) or sum(totals) > GROUP_LIMIT:
        raise ValueError("Invalid group directory or expanded size.")
    columns = []
    for total in totals:
        column = section(total)
        if len(column) != total:
            raise ValueError("Grouped column length mismatch.")
        columns.append(memoryview(column))
    if pos != len(data):
        raise ValueError("Trailing data in grouped payload.")
    return rows, columns


def group_frames(source, codec, seq, first, raw, crc):
    """Read one contiguous codec 5 group and check each restored member separately."""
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
        if (stream != 1 or encoding != 5 or pad or number != seq + index
                or not 0 < raw <= ARCHIVE_LIMIT or not 3 <= stored <= LIMIT + 65536):
            raise ValueError("Invalid grouped frame header.")
        packet = source.read(stored)
        if len(packet) != stored or packet[:2] != bytes((index, count)):
            raise ValueError("Truncated or out-of-order grouped frame.")
        packed.extend(packet[2:])
        members.append((raw, stored, crc))

    rows, columns = group_sections(packed, count, codec)
    del packed
    for (raw, stored, crc), (sizes, fields) in zip(members, rows):
        frame = bytearray()
        for i, length in enumerate(sizes):
            part = columns[i][:length]
            columns[i] = columns[i][length:]
            if i == 0:
                part = restore_qpc(part, raw)
            if i < GROUP_COLUMNS - 1:
                append_varint(frame, len(part))
            elif fields:
                part = restore_fields(part, raw - len(frame))
            if len(frame) + len(part) > raw:
                raise ValueError("Grouped member exceeds its declared size.")
            frame.extend(part)
        data = decode_counters(frame, raw, artwork=True)
        if zlib.crc32(data) != crc:
            raise ValueError("Grouped frame checksum mismatch.")
        yield 1, data, stored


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
        limit = ARCHIVE_LIMIT if encoding in (3, 4, 5) else LIMIT
        if (stream > header[8]+1 or encoding > (5 if stream == 1 else 1) or not 0 < raw <= limit
                or not 0 < stored <= LIMIT+65536):
            raise ValueError("Unsupported frame format or size.")
        data = source.read(stored)
        if len(data) != stored:
            raise ValueError("Truncated frame.")
        if encoding == 5:
            yield from group_frames(source, codec, sequence, data, raw, crc)
            sequence += data[1] - 1
            continue
        if encoding:
            size = codec.frame_content_size(data)
            if size not in (-1, codec.CONTENTSIZE_UNKNOWN) and not 0 < size <= raw:
                raise ValueError("Invalid zstd frame size.")
            reader = archive if encoding in (3, 4) else decoder
            data = reader.decompress(data, max_output_size=raw, allow_extra_data=False)
            if encoding == 2:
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
