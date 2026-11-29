"""Generate small negative guests independently of either guest compiler."""

CASES = {
    "wrong-version": {
        "version": "i32.const 2",
    },
    "capability": {
        "imports": '(import "wasi_snapshot_preview1" "fd_write" (func))',
    },
    "start": {
        "imports": "(func $start) (start $start)",
    },
    "memory": {
        "memory": "5 5",
    },
    "grow": {
        "transform": "i32.const 5 memory.grow drop local.get 0",
    },
    "bad-pointer": {
        "buffer": "i32.const 65535",
    },
    "bad-length": {
        "transform": "i32.const 0 i32.const 42 i32.store8 i32.const 1025",
    },
    "trap": {
        "transform": "i32.const 0 i32.const 42 i32.store8 unreachable",
    },
    "spin": {
        "transform": "i32.const 0 i32.const 42 i32.store8 loop br 0 end local.get 0",
    },
    "missing-entry": {
        "export": "unrelated",
    },
}


def module(options):
    return f"""(module
    {options.get('imports', '')}
    (memory (export "memory") {options.get('memory', '1 4')})
    (func (export "abi_version") (result i32) {options.get('version', 'i32.const 1')})
    (func (export "buffer") (result i32) {options.get('buffer', 'i32.const 0')})
    (func (export "{options.get('export', 'transform')}") (param i32) (result i32)
        {options.get('transform', 'local.get 0')})
)
"""
