# Microcode profiles

A profile is one JSON file that describes the control words of one machine. The
microcode plugin reads it for the list of records and for Decode. A new
machine needs a new file. The plugin and hiewbie stay the same.

Name the file `NAME.ucode.json`. The JSON Schema
[ucode.schema.json](ucode.schema.json) lets an editor complete and check it while
you write. The plugin checks more, such as rules that overlap, and names the place
of the first mistake: `$.rules[2].mask: 0x1f0 has more than 8 bits`. If the file is
not JSON, the message has the line.

## An example

[demo-transfer.ucode.json](profiles/demo-transfer.ucode.json) describes an
invented machine whose words have 8 bits:

```json
{
  "schema": 1, "id": "demo.transfer", "revision": "1.0.0",
  "record": { "bytes": 1, "endian": "little", "bits": 8 },
  "fields": { "src": [3, 2], "dst": [1, 0] },
  "tables": { "reg": { "0": "R0", "1": "R1", "2": "R2", "3": "R3" } },
  "rules": [{
    "mask": "0xf0", "value": "0xa0",
    "ops": [{
      "name": "MOV",
      "args": [
        { "field": "src", "table": "reg" },
        { "field": "dst", "table": "reg" }
      ]
    }]
  }]
}
```

The bytes `A6 00 A9` of [demo-transfer.bin](profiles/demo-transfer.bin) give
three records:

| Byte | Bits | Row |
| --- | --- | --- |
| `A6` | `1010 01 10` | `MOV R1, R2` |
| `00` | no rule | `#UNK ; word 0x0` |
| `A9` | `1010 10 01` | `MOV R2, R1` |

## Identity

| Field | Meaning |
| --- | --- |
| `schema` | The version of this format. It is 1. The plugin refuses other versions |
| `id`, `revision` | The name of the machine and the version of the profile, 1 to 40 letters, digits, dots, hyphens or underscores |
| `name` | The heading of the listing, up to 60 characters. Without it the heading is `id` |
| `provenance`, `evidence`, `limitations` | Lists of text for the people who read the file: the sources, what supports the facts, and what is open. Up to 16 entries of 400 characters |
| `$schema` | The place of the JSON Schema for editors |

These versions are independent of the version of the plugin and of hiewbie.

## Records

`record` says how bytes become a word:

- `bytes`: the size of each record, 1 to 8.
- `bits`: the size of the word, 1 to 64. The word is the low bits of the record.
- `endian`: `little` or `big`. A record of more than one byte needs it.
- `padding`: `zero` or `ignore`. With `zero`, the default, a record whose upper
  bits are not zero shows as `#UNK` with that reason.

Bit 0 is the least significant bit of the word after the bytes are in order.

Records do not share bytes. Pack a stream of words that cross byte boundaries, for
example 21 bits after 21 bits, into whole bytes first. Records of different sizes in
one file are not supported.

## Fields and tables

A field is a list of bit positions, **the most significant bit of the field
first**. `[3, 2]` reads bits 3 and 2 in their usual order, and `[15, 14, 12, 11, 13]`
reads a field whose bits are out of order. Fields can share bits, because a bit can
mean one thing in one kind of word and another thing in the next.

A table gives names to numbers. Its keys are decimal or start with `0x`. An operand
chooses its table where it is used, so the same number can have one name as a source
and another as a destination. A number without a name stays visible: `cond=0x9?`.

## Rules

A word matches a rule when `(word & mask) == value`. Masks and values are text such
as `"0x1f"`, because many programs round large JSON numbers.

No word can match two rules. The plugin refuses such a profile, so the order of the
rules has no effect. Two rules are separate if their masks share a bit in which their
values differ. A word without a rule shows as `#UNK`.

A rule has 1 to 8 operations in `ops`, which run at the same time, and up to 8
`flags`. The row separates the operations with `|` and ends with the names of the
flags whose `bit` is set: `SIGMA -> none | SUBT tmpA [F]`.

An operation has these fields:

| Field | Meaning |
| --- | --- |
| `name` | Text, or `{"field": …, "table": …}` for a name that depends on the word |
| `args` | Up to 8 operands |
| `form` | `prefix` shows `MOV R1, R2`. `infix` shows the name between two operands: `R1 -> R2` |
| `unless` | A mask and a value. A word that matches them does not have this operation |
| `target` | Where the operation leads. See [Targets](#targets) |

An operand is one of:

- text, for a register that is always the same;
- `{"field": …, "table": …}` for a name from a table;
- `{"field": …}` for a number in hex, or in decimal with `"format": "decimal"`.

If `unless` removes every operation of a word, the row says `(no operation)`.

## Targets

The number of a record is not the address that the machine uses. Many control stores
have gaps, or one record at several addresses. `addresses` describes the relation:

```json
"addresses": {
  "bits": 13,
  "map": [{ "record": 0, "count": 16, "address": "0x100" }],
  "tables": { "entries": { "0": "0x104" } }
}
```

- `bits` is the size of an address, 1 to 63.
- `map` has runs of records with consecutive addresses. Here record 5 has the address
  `105h`. The listing gets a column with the addresses.
- `tables` has addresses that a field selects.

An operation leads to a record with one of these forms:

- `"target": {"kind": "branch", "low": "to"}`: the field `to` replaces the low bits of
  the address of the record itself.
- `"target": {"kind": "call", "field": "to", "table": "entries"}`: the field selects an
  address in a table of `addresses`.

`kind` is `jump`, `branch` or `call`. The operand with the field of the target becomes
the link. If no operand shows that field, the name of the operation is the link.

There is a link only when the profile gives exactly one record for the address and
the record is complete in the file. With `low`, the record itself also needs exactly
one address. Otherwise the row shows the number or name of the field and has no link.

## Limits

| Item | Limit |
| --- | ---: |
| Fields | 64, each up to 64 bits |
| Tables | 64 |
| Entries in all tables | 4,096 |
| Rules | 1,024 |
| Runs in `map` | 1,024 |
| Entries in all address tables | 4,096 |
| Names of fields, tables, operations and flags, and entries | 24 characters |
| Values in the file | 65,536 |

Decode takes profiles of up to 60 KiB, and the list takes larger ones. A row has room for
120 characters in the list and for 80 in Decode, so a word with many operations loses the
last ones. The text that a row can show is printable
ASCII. A profile has no expressions, scripts or includes and cannot name another
file or address on the network.

## Test a profile

Write a few words by hand, one for each rule, and compare the rows with your source. From
the root of the repository:

```sh
printf '\246\000\251' > words.bin
hiewbie --run-extension plugins/microcode/microcode.hxe \
  --extension-argument profile=plugins/microcode/profiles/demo-transfer.ucode.json \
  --json words.bin
```

To add a profile to this repository, put it into [profiles](profiles) and the words
with their expected rows into [vectors](vectors). Work out the rows from your source
and not with the plugin. `the_shipped_profiles_decode_their_vectors` in
[tests.rs](../microcode-profile/src/tests.rs) lists the pairs. Record the sources in
`provenance` and in [References and reuse](../../docs/references-and-reuse.md). Do not
add dumps of a control store.
