"""XOR the marked block with a key. Answers: the key in hexadecimal."""
import hiew

start, _, size = hiew.Data.GetSel()
key = bytes.fromhex(hiew.GetString("Key", 64) or "")
if not size or not key:
    raise SystemExit("mark a block and write the key into Answers")
data = hiew.Data.GetSelData()
hiew.FileWrite(start, bytes(byte ^ key[index % len(key)] for index, byte in enumerate(data)))
