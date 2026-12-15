# CopyAs public UI reference

Source revision: [`merces/hem-copyas` `4a9a9492`](https://github.com/merces/hem-copyas/tree/4a9a9492bf1b020385e0b817bfcd0bc0f9a484f1).
The public [CopyAs image](https://github.com/merces/hem-copyas/blob/4a9a9492bf1b020385e0b817bfcd0bc0f9a484f1/assets/hem-copyas_200.png)
remains at its source; no frame or plugin binary is distributed here. It shows
a centered cyan `CopyAs` menu over the hex viewport, a black selected row,
blue unselected choices, a right and bottom shadow, and the editor's status
and function-key rows still visible. The displayed screen does not identify a
HIEW version, so it cannot establish a version-specific change.

The shared HEM menu renderer corrected in [the Kiewtai UI record](kiewtai-public-ui.md)
uses the module's requested width, a cyan surface, and a dark selected row.
Those visible details are consistent with this CopyAs image. The separate
[Windows CopyAs comparison](windows-hiew-comparison.json) checks its module
execution; the image does not establish exact clipboard bytes, menu keyboard
behavior, or every cell of the original screen.
