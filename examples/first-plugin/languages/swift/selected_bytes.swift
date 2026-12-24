// A first hiewbie plugin in Swift. It reports how many bytes are selected.
nonisolated(unsafe) var input = InlineArray<65536, UInt8>(repeating: 0)
nonisolated(unsafe) var report = InlineArray<64, UInt8>(repeating: 0)

// The version of the interface that this plugin uses.
@_cdecl("hiewbie_abi")
func abi() -> Int32 { 1 }

// The editor asks for a place for the bytes of the block, 64 KiB at most.
@_cdecl("hiewbie_input")
func place(_ length: Int32) -> UnsafeMutableRawPointer {
    withUnsafeMutablePointer(to: &input) { UnsafeMutableRawPointer($0) }
}

// The bytes are in their place. Write the report and return its length.
@_cdecl("hiewbie_analyze")
func analyze(_ length: Int32) -> Int32 {
    let text: StaticString = "M Selected bytes: "
    var end = 0
    func write(_ byte: UInt8) {
        report[end] = byte
        end += 1
    }
    for index in 0..<text.utf8CodeUnitCount { write(text.utf8Start[index]) }
    var unit: Int32 = 1
    while length / unit >= 10 { unit *= 10 }
    while unit > 0 {
        write(UInt8(48 + length / unit % 10))
        unit /= 10
    }
    write(10)
    return Int32(end)
}

// The editor asks where the report is.
@_cdecl("hiewbie_output")
func output() -> UnsafeMutableRawPointer {
    withUnsafeMutablePointer(to: &report) { UnsafeMutableRawPointer($0) }
}
