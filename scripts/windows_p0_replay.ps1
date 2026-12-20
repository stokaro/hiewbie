# Called by windows_prompt_smoke.ps1 in its isolated console. Exercise checks the
# native process, input modes, primary buffer, final file bytes and clean exit.
function Expect-P0Title([string] $Address, [bool] $Editing) {
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    do {
        $title = [PromptConsole]::Screen().Split([char]10)[0]
        if ($title.Contains($Address) -and $title.Contains('EDITMODE') -eq $Editing) { return }
        if ($editor.HasExited) { throw "Editor exited before showing $Address." }
        Start-Sleep -Milliseconds 40
    } while ($deadline.Elapsed.TotalSeconds -lt 15)
    throw "P0 expected cursor $Address and editing $Editing, saw $title"
}

function Send-P0Digits([string] $Text) {
    foreach ($digit in $Text.ToCharArray()) {
        $code = if ([char]::IsDigit($digit)) { 'D' + $digit } else { [string] $digit }
        Send-Key $code ([int] $digit)
    }
}

function Invoke-P0Replay([string] $Directory) {
    $cases = Get-Content -LiteralPath (Join-Path $Directory 'cases.json') -Raw | ConvertFrom-Json
    if ($cases.Count -ne 12) { throw 'Incomplete P0 replay.' }
    # Treat generated inputs as immutable. Like the other prompt tests, create
    # the working copies under the runner's temp directory with its own owner.
    $workspace = Join-Path $root 'p0'
    [void] [IO.Directory]::CreateDirectory($workspace)
    foreach ($case in $cases) {
        $label = $case.name + '.bin'
        $original = [IO.File]::ReadAllBytes((Join-Path $Directory $label))
        $expected = [IO.File]::ReadAllBytes((Join-Path $Directory ($case.name + '.out')))
        if ($case.check_read_only) {
            Exercise $label $original {
                Send-Key F3
                Expect-Screen 'the document is open read-only' 'EDITMODE'
                Expect-Screen 'FRO'
                Expect-P0Title '00000000' $false
            } -HexOptions '--read-only' -FixtureDirectory $workspace
        }
        if ($case.pattern) {
            Exercise $label $original {
                Send-Key F7
                Expect-Screen 'Hex:'
                foreach ($octet in $case.pattern) {
                    Send-P0Digits ('{0:X2}' -f $octet)
                }
                Send-Key Enter 13
                for ($i = 0; $i -lt $case.hits.Count; $i++) {
                    if ($i -and $null -ne $case.goto_before_repeat) {
                        Send-Key F5
                        Send-P0Digits ('{0:X}' -f $case.goto_before_repeat)
                        Send-Key Enter 13
                        Expect-P0Title ('{0:X8}' -f $case.goto_before_repeat) $false
                    }
                    if ($i) { Send-Key F7 0 $shift }
                    Expect-P0Title ('{0:X8}' -f $case.hits[$i]) $false
                }
            } -HexOptions '--kbd-flush off' -FixtureDirectory $workspace
            continue
        }
        $macro = $case.name + '.json'
        [IO.File]::Copy((Join-Path $Directory $macro), (Join-Path $workspace $macro))
        $saved = $null
        if ($case.save) { $saved = $expected }
        Exercise $label $original {
            Expect-Screen "Replayed $($case.commands) commands"
            Expect-P0Title $case.title $case.save
            if ($case.check_read_only) {
                Expect-Screen 'FWO EDITMODE'
                Send-Key F1
                Expect-Screen '[HexEdit]'
                Send-Key Escape 27
                Expect-Screen 'EDITMODE' '[HexEdit]'
                Expect-P0Title $case.title $true
            }
            Assert-Unchanged
            if ($case.save) {
                Send-Key F9
                Expect-Screen 'FUO' 'EDITMODE'
                Assert-Bytes $expected
            }
        } -SavedBytes $saved -HexOptions "--kbd-flush off --macro $macro" -FixtureDirectory $workspace
        if ($case.reopen) {
            Exercise $label $expected {
                $marker = [BitConverter]::ToString($expected, 0, 4).Replace('-', ' ')
                Expect-Screen $marker 'EDITMODE'
                Expect-Screen 'FRO'
            } -FixtureDirectory $workspace -Reopen
        }
    }
    Write-Output 'PASS: UX-OPS-04 shared P0 command, search and edit results in ConPTY'
}
