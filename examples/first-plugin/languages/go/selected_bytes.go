// A first hiewbie plugin in Go. It reports how many bytes are selected.
package main

import (
	"strconv"
	"unsafe"
)

var input, report []byte

// The version of the interface that this plugin uses.
//
//export hiewbie_abi
func abi() int32 { return 1 }

// The editor asks for a place for the bytes of the block, 64 KiB at most.
//
//export hiewbie_input
func place(length int32) *byte {
	input = make([]byte, length)
	return unsafe.SliceData(input)
}

// The bytes are in their place. Write the report and return its length.
//
//export hiewbie_analyze
func analyze(length int32) int32 {
	report = []byte("M Selected bytes: " + strconv.Itoa(int(length)) + "\n")
	return int32(len(report))
}

// The editor asks where the report is.
//
//export hiewbie_output
func output() *byte { return unsafe.SliceData(report) }

func main() {}
