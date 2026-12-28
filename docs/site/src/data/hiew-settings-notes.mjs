// What the import does with each name of hiew8.ini. The three kinds are those
// of docs/evidence/hiew-8.63-settings-inventory.json.
//
//   keys    names of the file
//   field   the field of a hiewbie profile
//   does    HTML
//   extra   the inventory does not have the names

const key = (name) => `<kbd>${name}</kbd>`;
const code = (name) => `<code>${name}</code>`;

export const settingNotes = {
  exact: [
    { keys: ['StartMode'], field: 'startup', does: 'The first view' },
    { keys: ['DefaultCodesize'], field: 'raw_decoder', does: 'The code of a file without a header, 16, 32 or 64 bits' },
    { keys: ['ArmCodeDetection'], field: 'arm_code_detection', does: 'Finds ARM code in a file without a header, as HIEW does' },
    { keys: ['Bar'], field: 'layout.bar', does: 'The position in the file: a bar on the left or the right, or a percentage' },
    { keys: ['Wrap', 'Tab', 'LineFeed'], field: 'text', does: 'Long lines, tabs and the ends of lines in Text' },
    { keys: ['JumpTable'], field: 'jump_table', does: 'The keys that follow a jump and come back' },
    { keys: ['ColorCodeNumber', 'ColorCodeMemory', 'ColorCodeName'], field: 'code_colors', does: 'The colors of numbers, addresses and names in the code' },
    { keys: ['AutoloadOrdinals'], field: 'autoload_ordinals', does: 'Reads the names of imports by number' },
    { keys: ['LineEditMode'], field: 'line_edit_mode', does: 'Fields start in overwrite or insert mode' },
    { keys: ['CursorShapeInvert'], field: 'cursor', does: 'Exchanges the two shapes of the cursor' },
    { keys: ['KbdFlush'], field: 'kbd_flush', does: 'Drops the keys that you typed too early' },
    { keys: ['Mouse'], field: 'mouse', does: 'The mouse' },
    { keys: ['HemPath'], extra: true, field: 'hem_directory', does: 'The folder with HEM modules. A relative path starts at the INI file' },
    { keys: ['RestoreMtime'], extra: true, field: 'restore_mtime', does: `${key('Esc')} restores the time of the file` },
  ],
  'additive-equivalent': [
    {
      keys: [
        'BgColorCodeLight', 'ColorBar', 'ColorCodeMnemonic', 'ColorCodeRegister', 'ColorCodeRet', 'ColorCodeString',
        'ColorCurrent', 'ColorEdit', 'ColorEditOut', 'ColorError', 'ColorFixup', 'ColorHeaderEditBChange',
        'ColorHeaderEditBold', 'ColorHeaderEditChange', 'ColorHeaderEditNorm', 'ColorHeaderEditWin', 'ColorHelp',
        'ColorHelpBold', 'ColorHelpText', 'ColorInfoBar', 'ColorJumpMarker', 'ColorKb', 'ColorKbNum', 'ColorKbOff',
        'ColorMacroPlay', 'ColorMacroRec', 'ColorMain', 'ColorMark', 'ColorMenu', 'ColorMenuBold', 'ColorMenuText',
        'ColorMsg', 'ColorStringsAnsi', 'ColorStringsEven', 'ColorStringsOdd', 'ColorTitle', 'ColorWin', 'ColorWinBold',
        'ColorWinInput',
      ],
      name: 'The other colors, such as ColorMain and ColorKb',
      does: `The profile chooses a whole palette from ${code('classic')}, ${code('high-contrast')}, ${code('monochrome')} and ${code('forest')}`,
    },
    {
      keys: ['FilelistRereadAlways', 'FlistShowHidden', 'FlistSizeInK', 'FlistSort', 'FlistSortReverse'],
      does: `Keys of the file list, ${key('F9')}: ${key('F2')} shows hidden files, ${key('F3')} to ${key('F8')} sort`,
    },
    {
      keys: ['MinStringLength', 'StringsShowOffset'],
      does: `Keys of the list of strings, ${key('Alt+F6')}: ${key('+')} and ${key('-')} change the shortest length, ${key('F2')} the offsets`,
    },
    {
      keys: ['NamesAutosave', 'ColorMarkersAutosave'],
      does: `${key('Ctrl+F10')} saves names and color marks, and hiewbie asks when you leave without saving`,
    },
    { keys: ['MacroPath'], does: `${key('F9')} and ${key('F10')} in the list of macros ask for the file` },
    { keys: ['XlatTableIndex'], does: `${key('F8')} in Text chooses the table, and ${code('text.encoding')} of the profile the first one` },
    { keys: ['CalcBaseNumber'], does: `The calculator, ${key('Alt+=')}, shows each result in several bases` },
    {
      keys: [
        'BlockLengthShowAlways', 'BlockMode', 'CodeHighlighting', 'GetBlockAtCursor', 'HexDelimiterChar',
        'KeysOtherNextSwap', 'NextFileSaveState', 'OpcodeShowBytes', 'RunningOffsetMask', 'ShowOffset', 'StepCtrlRight',
        'TargetJumpMarker',
      ],
      does: 'No setting',
    },
  ],
  'intentional-difference': [
    { keys: ['MacroDelay', 'MacroStopIfSearchFail'], does: 'Each macro has its own delay and its own rule for a failed search' },
    { keys: ['AutoCodeSize'], does: 'The header of the file decides, and the profile only for a file without one' },
    { keys: ['PackInt3', 'PackNops'], does: 'Up to 15 equal NOP or INT3 bytes always share a row' },
    { keys: ['ShortImmed', 'SignDisplacement', 'SignImmediate'], does: 'One notation for numbers, so that searches and jumps read the same text' },
    { keys: ['DllNameInComment'], does: 'The names of imports are in the code, and comments are only yours' },
    {
      keys: [
        'Beep', 'ConfirmDestructiveOperations', 'ConfirmExitByEsc', 'IgnoreDiskError', 'ReopenAfterEdit', 'ScanStep',
        'SuppressPrepareError', 'wow64Disable',
      ],
      does: 'hiewbie has one fixed behavior for questions, errors, saving and long searches',
    },
    {
      keys: ['Savefile', 'SavefileAtExit'],
      does:
        '<kbd>Ctrl+F10</kbd> writes <code>hiewbie.sav</code>, and the option <code>--state hiewbie.sav</code> reads it. ' +
        'With <code>remember_position</code> in the profile hiewbie comes back to the place in each file without a key',
    },
  ],
};
