//! Named A64 prefetch hints shared by PRFM, PRFUM, and literal assembly.

// Operations 24–31 require form-specific handling. In particular, IR belongs
// to unsigned immediate PRFM, and the same selector in a register form can be RPRFM.
pub(crate) const CACHE_HINTS: [&str; 24] = [
    "pldl1keep",
    "pldl1strm",
    "pldl2keep",
    "pldl2strm",
    "pldl3keep",
    "pldl3strm",
    "pldslckeep",
    "pldslcstrm",
    "plil1keep",
    "plil1strm",
    "plil2keep",
    "plil2strm",
    "plil3keep",
    "plil3strm",
    "plislckeep",
    "plislcstrm",
    "pstl1keep",
    "pstl1strm",
    "pstl2keep",
    "pstl2strm",
    "pstl3keep",
    "pstl3strm",
    "pstslckeep",
    "pstslcstrm",
];
