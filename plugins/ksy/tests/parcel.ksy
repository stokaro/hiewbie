# A made-up format for the tests of this plugin. License: MIT, as the plugin.
meta:
  id: parcel
  title: Parcel
  endian: le
  encoding: ASCII
doc: |
  One field of each kind: numbers, bits, texts,
  lists and a type that depends on a number.
seq:
  - id: magic
    contents: PARC
  - id: version
    type: u2
    valid: 1
  - id: count
    type: u2
    doc: How many items follow
  - id: number
    type: u2be
  - id: flag
    type: b1
  - id: small
    type: b3
  - id: mode
    type: b4
    enum: modes
  - id: items
    type: item
    repeat: expr
    repeat-expr: count
  - id: name
    type: strz
  - id: down
    type: u1
    repeat: until
    repeat-until: _ == 0
  - id: rest
    size-eos: true
    if: version > 1
instances:
  first_text:
    pos: 0x11
    size: items[0].len - 4   # inside the first item
    type: str
  total:
    value: items[0].len + items[1].len
types:
  item:
    seq:
      - id: code
        type: u2
        enum: codes
      - id: len
        type: u2
      - id: body
        size: len
        type:
          switch-on: code
          cases:
            'codes::note': note
            'codes::list': numbers
    instances:
      end:
        value: len + (code == codes::note ? 6 : 4)
  note:
    seq:
      - id: signed
        type: s2
      - id: text
        type: str
        size-eos: true
        pad-right: 0
  numbers:
    seq:
      - id: numbers
        type: f4
        repeat: eos
enums:
  codes:
    1: note
    2:
      id: list
      doc: Numbers
  modes: {5: slow, 6: fast}
