"""Open the document that a zlib stream in the marked block holds."""
import zlib

import hiew
import hiewbie

LIMIT = 15 * 1024 * 1024

packed = hiew.Data.GetSelData()
if packed is None:
    raise SystemExit("mark the packed bytes first")
stream = zlib.decompressobj()
data = stream.decompress(packed, LIMIT)
if stream.unconsumed_tail:
    raise SystemExit(f"the stream holds more than {LIMIT} bytes")
if not stream.eof:
    raise SystemExit(f"the stream is cut after {len(data)} bytes")
hiewbie.derive("inflated.bin", data)
print(f"{len(packed) - len(stream.unused_data)} packed bytes hold {len(data)}")
