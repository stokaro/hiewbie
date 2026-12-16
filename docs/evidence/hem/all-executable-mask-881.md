# HIEW 8.81 all-executable HEM mask

HIEW's [8.81 release note](https://eugenys.blogspot.com/2024/03/881.html)
assigns an all-executable meaning to the minimum `HEM_FLAG_FILEMASK` dating
from SDK 0.50. The pinned [SDK history](https://github.com/0xeb/hiew-sdk-cpp/blob/f7d11ccea798cdd8f1fba4aa2a674aa8e8e9473d/src/hiewsdk/hem_en.txt#L528-L532)
places TE32 in SDK 0.52 and TE64 in 0.53. The [flag declarations](https://github.com/0xeb/hiew-sdk-cpp/blob/f7d11ccea798cdd8f1fba4aa2a674aa8e8e9473d/src/hiewsdk/hem.h#L133-L153)
make the complete SDK 0.50 file mask `0x0000FFD8`; adding TE32 gives
`0x0001FFD8`, and adding TE64 gives `0x0003FFD8`.

The shared eligibility decision treats a module whose file bits contain all
of `0x0000FFD8` as accepting TE32 and TE64. It does not infer that meaning
from a numeric threshold or a partial legacy mask. A narrow PE-only module
remains PE-only. View mode and marked-block requirements are checked
independently, and ordinary-file and disk kinds retain literal bit matching.
F11 and direct `--run-hem` use the same eligibility decision and diagnostic.

The regression uses a generated PE32 HEM fixture with only its registration
mask changed and generated TE32, TE64, and PE32 inputs. It also checks a mask
missing one SDK 0.50 bit and a PE-only mask as controls. The unit test covers
all three complete-mask values and the mode/block restrictions. This is
source-defined HIEW 8.81 behavior; no licensed HIEW 8.81 cell or action
record is claimed here. The helper still identifies itself as HIEW 8.63 and
SDK 0.52, preserving that functional baseline.
