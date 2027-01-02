"""Write the marked block as source text. Answers: C, Python or Pascal."""
import hiew

data = hiew.Data.GetSelData()
if data is None:
    raise SystemExit("mark a block first")
menu = hiew.Menu()
menu.Create("Copy as", ["C", "Python", "Pascal"], width=20)
choice, _ = menu.Show()
rows = [data[start:start + 12] for start in range(0, len(data), 12)]
if choice == 0:
    print(f"static const unsigned char data[{len(data)}] = {{")
    for row in rows:
        print("    " + " ".join(f"0x{byte:02x}," for byte in row))
    print("};")
elif choice == 1:
    print("data = bytes.fromhex(")
    for row in rows:
        print(f'    "{row.hex(" ")} "')
    print(")")
elif choice == 2:
    print(f"const data: array[0..{len(data) - 1}] of Byte = (")
    for number, row in enumerate(rows, 1):
        print("  " + ", ".join(f"${byte:02X}" for byte in row) + ("," if number < len(rows) else ""))
    print(");")
