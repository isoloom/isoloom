# The seed of a VM on XCP-ng: a minimal ISO 9660 image of the files in a folder, labelled CIDATA
# (cloud-init's NoCloud), made in the host's control domain, which has Python but no ISO or FAT tool.
# Usage: python3 seed_iso.py <folder> <image>
import os, struct, sys, time
src, out = sys.argv[1], sys.argv[2]
S = 2048
names = sorted(os.listdir(src))
data = [open(os.path.join(src, n), "rb").read() for n in names]
both32 = lambda v: struct.pack("<I", v) + struct.pack(">I", v)
both16 = lambda v: struct.pack("<H", v) + struct.pack(">H", v)
t = time.gmtime()
stamp = bytes([t.tm_year - 1900, t.tm_mon, t.tm_mday, t.tm_hour, t.tm_min, t.tm_sec, 0])
def record(name, extent, size, flags):
    r = bytes([0, 0]) + both32(extent) + both32(size) + stamp + bytes([flags, 0, 0]) + both16(1) + bytes([len(name)]) + name
    if len(r) % 2:
        r += b"\0"
    return bytes([len(r)]) + r[1:]
root, first = 20, 21
extents, at = [], first
for d in data:
    extents.append(at)
    at += max(1, -(-len(d) // S))
total = at
entries = record(b"\0", root, S, 2) + record(b"\1", root, S, 2)
for n, d, e in zip(names, data, extents):
    entries += record(n.encode() + b";1", e, len(d), 0)
assert len(entries) <= S
def pad(s, n):
    return s.encode().ljust(n, b" ")
pvd = (bytes([1]) + b"CD001" + bytes([1, 0]) + pad("", 32) + pad("CIDATA", 32) + bytes(8) + both32(total) + bytes(32)
       + both16(1) + both16(1) + both16(S) + both32(10) + struct.pack("<I", 18) + bytes(4) + struct.pack(">I", 19) + bytes(4)
       + record(b"\0", root, S, 2) + pad("", 128) * 4 + pad("", 37) * 3 + (b"0" * 16 + b"\0") * 4 + bytes([1, 0]))
lpt = bytes([1, 0]) + struct.pack("<I", root) + struct.pack("<H", 1) + b"\0\0"
mpt = bytes([1, 0]) + struct.pack(">I", root) + struct.pack(">H", 1) + b"\0\0"
term = bytes([255]) + b"CD001" + bytes([1])
img = bytearray(total * S)
for sector, blob in [(16, pvd), (17, term), (18, lpt), (19, mpt), (20, entries)]:
    img[sector * S:sector * S + len(blob)] = blob
for d, e in zip(data, extents):
    img[e * S:e * S + len(d)] = d
open(out, "wb").write(img)
