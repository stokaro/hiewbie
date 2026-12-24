// A first hiewbie plugin in AssemblyScript. It reports how many bytes are selected.

const INPUT = memory.data(64 * 1024);
const REPORT = memory.data(64);

// The version of the interface that this plugin uses.
export function hiewbie_abi(): i32 {
  return 1;
}

// The editor asks for a place for the bytes of the block, 64 KiB at most.
export function hiewbie_input(length: i32): usize {
  return INPUT;
}

// The bytes are in their place. Write the report and return its length.
export function hiewbie_analyze(length: i32): i32 {
  const text = "M Selected bytes: ";
  let end = REPORT + String.UTF8.encodeUnsafe(changetype<usize>(text), text.length, REPORT);
  let unit = 1;
  while (length / unit >= 10) unit *= 10;
  for (; unit > 0; unit /= 10) store<u8>(end++, 48 + ((length / unit) % 10));
  store<u8>(end++, 10);
  return <i32>(end - REPORT);
}

// The editor asks where the report is.
export function hiewbie_output(): usize {
  return REPORT;
}
