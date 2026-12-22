//! The names are made for these tests. `UnDecorateSymbolName` of Windows
//! Server 2022 gives the same texts, apart from `__ptr64` and spaces. It also
//! leaves out the first `const` of `ns::x`.

use super::*;

#[test]
fn declarations_have_the_text_that_windows_writes() {
    for (name, expected) in [
        ("?f@@YAXXZ", "void __cdecl f(void)"),
        ("?f@@YAXHZZ", "void __cdecl f(int,...)"),
        ("?f@@YAHPEBDPEAX@Z", "int __cdecl f(char const *,void *)"),
        ("?f@@YGHPBDPAX@Z", "int __stdcall f(char const *,void *)"),
        ("?f@@YQXXZ", "void __vectorcall f(void)"),
        ("?f@@YAXX_E", "void __cdecl f(void) noexcept"),
        ("?x@@3HA", "int x"),
        ("?x@@3PEBDEB", "char const * const x"),
        ("?x@ns@@3QAY02HA", "int (* const ns::x)[3]"),
        (
            "?count@Shape@gfx@@2_KB",
            "public: static unsigned __int64 const gfx::Shape::count",
        ),
        (
            "?Draw@Shape@gfx@@QEAAHPEBD_N@Z",
            "public: int __cdecl gfx::Shape::Draw(char const *,bool)",
        ),
        (
            "?Name@Shape@@UEBAPEBDXZ",
            "public: virtual char const * __cdecl Shape::Name(void)const",
        ),
        (
            "?Get@A@@QEGBAXXZ",
            "public: void __cdecl A::Get(void)const&",
        ),
        ("?Get@A@@QEHAAXXZ", "public: void __cdecl A::Get(void)&&"),
        (
            "?f@@YAXPEIAHPEFBH@Z",
            "void __cdecl f(int * __restrict,int const __unaligned *)",
        ),
        ("??0A@@QEAA@XZ", "public: __cdecl A::A(void)"),
        ("??1A@@UEAA@XZ", "public: virtual __cdecl A::~A(void)"),
        (
            "??4A@@QEAAAEAV0@$$QEAV0@@Z",
            "public: class A & __cdecl A::operator=(class A &&)",
        ),
        (
            "??BA@@QEBA_NXZ",
            "public: __cdecl A::operator bool(void)const",
        ),
        (
            "??2@YAPEAX_K@Z",
            "void * __cdecl operator new(unsigned __int64)",
        ),
        (
            "??__K_deg@@YANO@Z",
            "double __cdecl operator \"\" _deg(long double)",
        ),
        (
            "??_7A@@6BB@@C@ns@@@",
            "const A::`vftable'{for `B's `ns::C'}",
        ),
        ("??_R0?AVA@@@8", "class A `RTTI Type Descriptor'"),
        (
            "??_R1A@?0A@EA@A@@8",
            "A::`RTTI Base Class Descriptor at (0,-1,0,64)'",
        ),
        ("??_C@_05COLMCDPH@Hello?$AA@", "`string'"),
        (
            "??_EA@@W7EAAPEAXI@Z",
            "[thunk]:public: virtual void * __cdecl A::`vector deleting destructor'`adjustor{8}' (unsigned int)",
        ),
        (
            "?f@A@@$4PPPPPPPM@A@EAAXXZ",
            "[thunk]:public: virtual void __cdecl A::f`vtordisp{4294967292,0}' (void)",
        ),
        (
            "??__Ex@@YAXXZ",
            "void __cdecl `dynamic initializer for 'x''(void)",
        ),
        ("?x@?1??f@@YAHXZ@4HA", "int `int __cdecl f(void)'::`2'::x"),
        (
            "?f@?A0x1234abcd@@YAXXZ",
            "void __cdecl `anonymous namespace'::f(void)",
        ),
        // Function pointers as parameters, results and targets.
        (
            "?on@@YAP6AHPEAX@ZP6AH0@Z@Z",
            "int (__cdecl*__cdecl on(int (__cdecl*)(void *)))(void *)",
        ),
        (
            "?f@@YAXPEAP6AXXZ@Z",
            "void __cdecl f(void (__cdecl**)(void))",
        ),
        (
            "?f@@YAXP8A@@EBAHH@Z@Z",
            "void __cdecl f(int (__cdecl A::*)(int)const)",
        ),
        ("?f@@YAXPEQA@@H@Z", "void __cdecl f(int A::*)"),
    ] {
        assert_eq!(
            undecorated_name(name).unwrap_or_default(),
            expected,
            "{name}"
        );
    }
}

#[test]
fn templates_and_back_references_repeat_the_right_names() {
    for (name, full, short) in [
        (
            "??$max@H@@YAHHH@Z",
            "int __cdecl max<int>(int,int)",
            "max<int>(int,int)",
        ),
        (
            "??$f@$0A@$0?0$0BAA@@@YAXXZ",
            "void __cdecl f<0,-1,256>(void)",
            "f<0,-1,256>(void)",
        ),
        (
            "?push@?$list@PEAUNode@ns@@@ns@@QEAAXAEBQEAUNode@2@@Z",
            "public: void __cdecl ns::list<struct ns::Node *>::push(struct ns::Node * const &)",
            "ns::list<ns::Node *>::push(ns::Node * const &)",
        ),
        (
            "??0?$list@V?$list@H@@@@QEAA@AEBV0@@Z",
            "public: __cdecl list<class list<int> >::list<class list<int> >(class list<class list<int> > const &)",
            "list<list<int> >::list<list<int> >(list<list<int> > const &)",
        ),
        (
            "??$?0H@A@@QEAA@H@Z",
            "public: __cdecl A::A<int>(int)",
            "A::A<int>(int)",
        ),
        (
            "?f@ns@@YAXHPEAHPEBUS@1@01@Z",
            "void __cdecl ns::f(int,int *,struct ns::S const *,int *,struct ns::S const *)",
            "ns::f(int,int *,ns::S const *,int *,ns::S const *)",
        ),
        (
            "?x@?1??f@@YAHXZ@4HA",
            "int `int __cdecl f(void)'::`2'::x",
            "`f'::`2'::x",
        ),
    ] {
        assert_eq!(undecorated_name(name).unwrap_or_default(), full, "{name}");
        assert_eq!(
            undecorated_signature(name).unwrap_or_default(),
            short,
            "{name}"
        );
    }
}

#[test]
fn other_names_have_no_declaration() {
    for name in [
        "",
        "?",
        "??",
        "main",
        "_main@4",
        "_ZN3foo3barEv",
        "?f",
        "?f@@",
        "?f@@YAX",
        "?f@@YAXXZ?",
        "?f@@YAXXZ_E",
        // References to a type and to a name that do not exist.
        "?f@@YAXPEAHPEBD2@Z",
        "?f@5@YAXXZ",
        "??0@QEAA@XZ",
        "?f@@YAX\u{e9}@Z",
        "?f\n@@YAXXZ",
        "??$f@$0QAAA@@@YAXXZ",
        "??$f@$0PPPPPPPPPPPPPPPPP@@@YAXXZ",
    ] {
        assert_eq!(undecorated_name(name), None, "{name:?}");
        assert_eq!(undecorated_signature(name), None, "{name:?}");
    }
}

#[test]
fn hostile_names_stop_at_the_limits() {
    let long = format!("?{}@@YAXXZ", "a".repeat(MAX_NAME));
    assert_eq!(undecorated_name(&long), None);
    let pointers = format!("?f@@YAX{}H@Z", "PEA".repeat(1000));
    assert_eq!(undecorated_name(&pointers), None);
    let templates = format!("?f@@YAX{}H{}@Z", "V?$a@".repeat(500), "@@@".repeat(500));
    assert_eq!(undecorated_name(&templates), None);
    // Every type repeats the previous ones ten times.
    let mut name = "?f@@YAX".to_owned();
    for digit in 0..10 {
        name += &format!("P6AX{}@Z", digit.to_string().repeat(10));
    }
    assert_eq!(undecorated_name(&format!("{name}@Z")), None);

    // Every prefix and every changed byte ends without a panic.
    let name = "??$f@V?$a@$0?0H@ns@@$1?g@@YAXXZ@?A0x1@@QEGBAP6AHP8b@@EAAXXZ@ZAEAY11$$CBH0@Z";
    for end in 0..name.len() {
        let _ = undecorated_name(&name[..end]);
        for byte in 0x20..0x7f {
            let mut changed = name.as_bytes().to_vec();
            changed[end] = byte;
            let changed = std::str::from_utf8(&changed).unwrap();
            if let Some(text) = undecorated_name(changed) {
                assert!(text.len() <= 3 * MAX_TEXT);
            }
        }
    }
}
