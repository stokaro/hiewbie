//! Exact public HEM artifacts whose recorded scenarios are qualified.
//!
//! Qualification is evidence about one immutable artifact. It is not an
//! execution permission: portable backends may offer other PE32 x86 modules
//! under their generic restricted policy as best effort.

/// An original module whose exact public artifact has a recorded qualification.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QualifiedModule {
    PeEntryPointHere105,
    XorBlock100,
    DosprogGoto001a,
    DosprogBlock100,
    DosprogBlockMd5100,
    DosprogMbytes2100,
    DosprogCrack004a,
    DosprogPeSplit100,
    DosprogPeWin9x100,
    Kiewtai050,
    SdkSample1120,
    SdkSample201,
    DosprogBlFile100,
    DosprogLocate001a,
    MercesCopyAs200,
    DosprogPeTail100,
}

impl QualifiedModule {
    pub const ALL: [Self; 16] = [
        Self::PeEntryPointHere105,
        Self::XorBlock100,
        Self::DosprogGoto001a,
        Self::DosprogBlock100,
        Self::DosprogBlockMd5100,
        Self::DosprogMbytes2100,
        Self::DosprogCrack004a,
        Self::DosprogPeSplit100,
        Self::DosprogPeWin9x100,
        Self::Kiewtai050,
        Self::SdkSample1120,
        Self::SdkSample201,
        Self::DosprogBlFile100,
        Self::DosprogLocate001a,
        Self::MercesCopyAs200,
        Self::DosprogPeTail100,
    ];

    /// Returns the qualification record for an exact SHA-256 digest.
    #[must_use]
    pub fn identify_digest(digest: &[u8]) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|artifact| digest == artifact.digest())
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::PeEntryPointHere105 => "PeEntryPointHere 1.05",
            Self::XorBlock100 => "XorBlock 1.00",
            Self::DosprogGoto001a => "dosprog GOTO 0.001a",
            Self::DosprogBlock100 => "dosprog BLOCK 1.00",
            Self::DosprogBlockMd5100 => "dosprog BL_MD5 1.00",
            Self::DosprogMbytes2100 => "dosprog MBYTES2 1.00",
            Self::DosprogCrack004a => "dosprog CRACK 0.004a",
            Self::DosprogPeSplit100 => "dosprog PE_SPLIT 1.00",
            Self::DosprogPeWin9x100 => "dosprog PE_WIN9X 1.00",
            Self::Kiewtai050 => "Kiewtai 0.5",
            Self::SdkSample1120 => "HEM SDK Sample1 1.20",
            Self::SdkSample201 => "HEM SDK Sample2 1.01",
            Self::DosprogBlFile100 => "dosprog BL_FILE 1.00",
            Self::DosprogLocate001a => "dosprog LOCATE 0.001a",
            Self::MercesCopyAs200 => "Merces CopyAs 2.00",
            Self::DosprogPeTail100 => "dosprog PE_TAIL 1.00",
        }
    }

    #[must_use]
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::PeEntryPointHere105 => "PeEntryPointHere.hem",
            Self::XorBlock100 => "XorBlock.hem",
            Self::DosprogGoto001a => "GOTO.HEM",
            Self::DosprogBlock100 => "BLOCK.HEM",
            Self::DosprogBlockMd5100 => "BL_MD5.HEM",
            Self::DosprogMbytes2100 => "MBYTES2.HEM",
            Self::DosprogCrack004a => "CRACK.HEM",
            Self::DosprogPeSplit100 => "PE_SPLIT.HEM",
            Self::DosprogPeWin9x100 => "PE_WIN9X.HEM",
            Self::Kiewtai050 => "kiewtai.hem",
            Self::SdkSample1120 => "Sample1.hem",
            Self::SdkSample201 => "Sample2.hem",
            Self::DosprogBlFile100 => "BL_FILE.HEM",
            Self::DosprogLocate001a => "locate.HEM",
            Self::MercesCopyAs200 => "CopyAs.hem",
            Self::DosprogPeTail100 => "PE_TAIL.hem",
        }
    }

    #[must_use]
    pub const fn digest(self) -> &'static [u8; 32] {
        match self {
            Self::PeEntryPointHere105 => &[
                0x8B, 0x8C, 0x67, 0xB8, 0xF5, 0x9D, 0x6B, 0x81, 0x4C, 0xE1, 0xB4, 0xB5, 0x83, 0x8F,
                0x7D, 0xC6, 0xA0, 0x64, 0xF0, 0x81, 0x86, 0xE3, 0xA1, 0x85, 0x08, 0xE2, 0x19, 0x6B,
                0xD7, 0x7F, 0x7B, 0x47,
            ],
            Self::XorBlock100 => &[
                0xB1, 0x1F, 0x24, 0x22, 0xF3, 0xF3, 0x26, 0xAF, 0xB1, 0x27, 0x46, 0x15, 0xAA, 0x7D,
                0xA2, 0x2E, 0x88, 0x9F, 0x38, 0x50, 0x55, 0x10, 0xCF, 0xA8, 0x7C, 0xB3, 0x12, 0x2B,
                0x8E, 0xAF, 0xC5, 0x4C,
            ],
            Self::DosprogGoto001a => &[
                0xF5, 0x7A, 0x1B, 0x63, 0xDA, 0x1D, 0xFA, 0x5A, 0x69, 0x08, 0x91, 0xC8, 0x43, 0x9E,
                0xCD, 0x29, 0x78, 0xBE, 0xDE, 0x8D, 0xD3, 0xBA, 0xB9, 0x5C, 0x3A, 0xAF, 0x57, 0x7D,
                0xA3, 0x33, 0xB2, 0xD9,
            ],
            Self::DosprogBlock100 => &[
                0x68, 0x2F, 0xF6, 0xE2, 0x3E, 0x86, 0xA8, 0x07, 0xCA, 0x86, 0x95, 0xF4, 0x7A, 0x9A,
                0x22, 0xF9, 0x5C, 0x03, 0x96, 0xF7, 0xF5, 0xF6, 0x98, 0x5F, 0xC6, 0x69, 0x47, 0x5A,
                0x05, 0x04, 0x87, 0x26,
            ],
            Self::DosprogBlockMd5100 => &[
                0xF2, 0x09, 0x31, 0xF3, 0xF9, 0x39, 0xE0, 0xFB, 0x16, 0xAC, 0xF7, 0xE6, 0x09, 0x64,
                0xFC, 0x45, 0xB0, 0x86, 0xD8, 0xA2, 0x43, 0xAB, 0xF3, 0xE4, 0xD5, 0x83, 0xB4, 0x77,
                0xF2, 0x1A, 0xE4, 0x30,
            ],
            Self::DosprogMbytes2100 => &[
                0xD9, 0xC1, 0x76, 0xF9, 0x33, 0xE2, 0x84, 0x0A, 0xDF, 0x2B, 0x36, 0xBE, 0x74, 0xA9,
                0x9B, 0x19, 0x6B, 0xE3, 0x29, 0xE9, 0x92, 0x7A, 0xA2, 0x1E, 0xC8, 0xF0, 0x5C, 0xF8,
                0x2A, 0x05, 0x5A, 0xE1,
            ],
            Self::DosprogCrack004a => &[
                0xDE, 0xCA, 0xFC, 0xB5, 0xB7, 0x25, 0x4A, 0xFA, 0xBC, 0x44, 0x35, 0x37, 0x72, 0xFE,
                0x22, 0xE0, 0x45, 0x32, 0xD8, 0x94, 0x30, 0x45, 0xFC, 0x05, 0xB1, 0x49, 0x72, 0x5A,
                0xB5, 0x2B, 0xB6, 0x7A,
            ],
            Self::DosprogPeSplit100 => &[
                0xD3, 0x07, 0x29, 0x4F, 0x44, 0x5E, 0x5C, 0x64, 0xD3, 0xE2, 0xFB, 0xC0, 0x63, 0xD4,
                0xD6, 0xAB, 0xEA, 0x6C, 0xE3, 0x39, 0x70, 0xBF, 0x9F, 0x4A, 0xE9, 0xAB, 0x45, 0x98,
                0xE3, 0x30, 0xA6, 0x70,
            ],
            Self::DosprogPeWin9x100 => &[
                0x80, 0x61, 0xF2, 0x02, 0xF7, 0x09, 0x0A, 0x66, 0xCA, 0x69, 0x34, 0x20, 0xC9, 0x4D,
                0x47, 0x2F, 0x84, 0x42, 0x8B, 0x9D, 0x69, 0x76, 0x7A, 0x86, 0x75, 0x1E, 0x37, 0xBB,
                0x8F, 0x42, 0xD5, 0xBA,
            ],
            Self::Kiewtai050 => &[
                0xDE, 0xFA, 0x2C, 0xB1, 0xAC, 0xD2, 0xCC, 0x71, 0xFF, 0x94, 0x48, 0x3F, 0x3F, 0x65,
                0x87, 0xA2, 0x27, 0x7A, 0x4C, 0xAA, 0xC5, 0x94, 0xFA, 0x11, 0x8C, 0x13, 0x52, 0x2A,
                0xCD, 0xB6, 0x3A, 0xB3,
            ],
            Self::SdkSample1120 => &[
                0x1F, 0x15, 0x5A, 0xEC, 0xB7, 0x17, 0xF1, 0x89, 0x9B, 0x21, 0xE0, 0xE0, 0xA0, 0x7F,
                0xE8, 0xAD, 0x1A, 0x62, 0xFE, 0x99, 0x6E, 0xFE, 0x45, 0x20, 0x7F, 0xD9, 0xEC, 0xB1,
                0xAE, 0x55, 0x7B, 0x11,
            ],
            Self::SdkSample201 => &[
                0x8E, 0x92, 0x1D, 0xA3, 0xA7, 0xA1, 0xC6, 0x07, 0xDC, 0x56, 0x2C, 0x6D, 0x86, 0x34,
                0xFA, 0x76, 0x90, 0x0A, 0x0B, 0x84, 0x06, 0x59, 0x6E, 0x2D, 0xB3, 0x1D, 0x8F, 0xFE,
                0x2E, 0xAC, 0x6B, 0x0D,
            ],
            Self::DosprogBlFile100 => &[
                0x07, 0x40, 0xD3, 0xE1, 0x4E, 0x68, 0x3D, 0x1B, 0xEC, 0x9D, 0xC0, 0x4B, 0x6E, 0xE9,
                0x79, 0xDE, 0x58, 0xDF, 0xE9, 0x1D, 0xD9, 0x1E, 0x91, 0x8F, 0xFF, 0x4C, 0xC4, 0x3A,
                0x6D, 0x99, 0xD8, 0xBB,
            ],
            Self::DosprogLocate001a => &[
                0x7F, 0x86, 0x94, 0x55, 0xE1, 0x68, 0xE8, 0xC0, 0x64, 0x74, 0xE4, 0x04, 0xB2, 0xC9,
                0x37, 0x0A, 0xE1, 0x9F, 0x5E, 0xD0, 0x23, 0x37, 0xA8, 0x41, 0xDA, 0x96, 0x1E, 0x6C,
                0x38, 0x59, 0xA7, 0x89,
            ],
            Self::MercesCopyAs200 => &[
                0xB8, 0x89, 0x0B, 0xA7, 0xDF, 0xED, 0x01, 0xC8, 0xA1, 0xBB, 0x95, 0xF4, 0x61, 0x85,
                0x59, 0x5C, 0xF9, 0x3C, 0x99, 0xD6, 0x69, 0x5B, 0x89, 0x91, 0xC2, 0x9E, 0x0F, 0x1A,
                0x82, 0x36, 0xE5, 0x79,
            ],
            Self::DosprogPeTail100 => &[
                0x33, 0xC7, 0x60, 0xB7, 0x1D, 0x25, 0x38, 0xCB, 0xF3, 0x94, 0x24, 0xA6, 0x9B, 0x85,
                0x3C, 0x06, 0xA5, 0xC6, 0x96, 0x8B, 0x6B, 0xC7, 0xB3, 0xD4, 0x19, 0x8F, 0xF5, 0xA7,
                0x56, 0xF4, 0x40, 0x12,
            ],
        }
    }
}

/// Whether one selected module has exact recorded compatibility evidence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Qualification {
    Qualified(QualifiedModule),
    BestEffort,
}

impl Qualification {
    #[must_use]
    pub fn from_digest(digest: &[u8]) -> Self {
        QualifiedModule::identify_digest(digest).map_or(Self::BestEffort, Self::Qualified)
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Qualified(_) => "Qualified",
            Self::BestEffort => "Best effort",
        }
    }

    #[must_use]
    pub const fn artifact(self) -> Option<QualifiedModule> {
        match self {
            Self::Qualified(artifact) => Some(artifact),
            Self::BestEffort => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Qualification, QualifiedModule};

    #[test]
    fn exact_digest_is_evidence_not_admission() {
        let artifact = QualifiedModule::Kiewtai050;
        assert_eq!(
            Qualification::from_digest(artifact.digest()),
            Qualification::Qualified(artifact)
        );
        assert_eq!(
            Qualification::from_digest(&[0xA5; 32]),
            Qualification::BestEffort
        );
        let bl_file = QualifiedModule::DosprogBlFile100;
        assert_eq!(
            Qualification::from_digest(bl_file.digest()),
            Qualification::Qualified(bl_file)
        );
        let copyas = QualifiedModule::MercesCopyAs200;
        assert_eq!(
            Qualification::from_digest(copyas.digest()),
            Qualification::Qualified(copyas)
        );
        // A different public CopyAs 2.00 build has the same apparent name.
        let other = crate::portable::parse_digest(
            "aa7d1197eb2f36c0fd83fa14e39321a5b27a3687e1e46244953131e0536a3a4d",
        )
        .unwrap();
        assert_eq!(
            Qualification::from_digest(&other),
            Qualification::BestEffort
        );
    }
}
