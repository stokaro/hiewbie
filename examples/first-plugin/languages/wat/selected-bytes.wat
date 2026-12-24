;; A first hiewbie plugin in the text form of WebAssembly. It reports how many bytes are selected.
(module
  (memory (export "memory") 2)
  (data (i32.const 0) "M Selected bytes: ")

  ;; The version of the interface that this plugin uses.
  (func (export "hiewbie_abi") (result i32) (i32.const 1))

  ;; The editor asks for a place for the bytes of the block, 64 KiB at most: the second page.
  (func (export "hiewbie_input") (param i32) (result i32) (i32.const 65536))

  ;; The bytes are in their place. Write the report and return its length.
  (func (export "hiewbie_analyze") (param $length i32) (result i32)
    (local $end i32) (local $unit i32)
    (local.set $end (i32.const 18))
    (local.set $unit (i32.const 1))
    (loop $wider
      (if (i32.ge_u (i32.div_u (local.get $length) (local.get $unit)) (i32.const 10))
        (then (local.set $unit (i32.mul (local.get $unit) (i32.const 10))) (br $wider))))
    (loop $digit
      (i32.store8 (local.get $end)
        (i32.add (i32.const 48)
          (i32.rem_u (i32.div_u (local.get $length) (local.get $unit)) (i32.const 10))))
      (local.set $end (i32.add (local.get $end) (i32.const 1)))
      (br_if $digit (local.tee $unit (i32.div_u (local.get $unit) (i32.const 10)))))
    (i32.store8 (local.get $end) (i32.const 10))
    (i32.add (local.get $end) (i32.const 1)))

  ;; The editor asks where the report is.
  (func (export "hiewbie_output") (result i32) (i32.const 0)))
