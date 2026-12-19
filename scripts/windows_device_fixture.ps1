# Sourced by the native Windows console replay. The only disks altered here
# are fixed VHD images created in the replay's private temporary directory.
# Keep the ordinary file names passed to Exercise short enough for its
# startup assertion to find the whole name in an 80-column Hex header.

function New-DeviceFixtureImage([string] $Name) {
    $image = Join-Path $root "$Name.vhd"
    $commands = Join-Path $root "$Name.diskpart"
    Set-Content -LiteralPath $commands -Encoding ASCII -Value (
        'create vdisk file="{0}" maximum=64 type=fixed' -f $image
    )
    $output = & diskpart.exe /s $commands
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath $image -PathType Leaf)) {
        throw "DiskPart could not create the disposable VHD.`n$($output -join "`n")"
    }
    return $image
}

function Get-FixtureDisk([string] $Image) {
    $mapped = @(Get-DiskImage -ImagePath $Image | Get-Disk)
    if ($mapped.Count -ne 1 -or $mapped[0].IsBoot -or $mapped[0].IsSystem -or
            $mapped[0].Size -ne 64MB -or $mapped[0].BusType -ne 'File Backed Virtual') {
        throw 'Expected a single disposable file-backed disk.'
    }
    return $mapped[0]
}

function Remove-FixtureAttachment([string] $Image) {
    $current = Get-DiskImage -ImagePath $Image -ErrorAction SilentlyContinue
    if ($current -and $current.Attached) { Dismount-DiskImage -ImagePath $Image | Out-Null }
}

function Set-FixtureByte([string] $Image, [long] $Offset, [byte] $Value) {
    $handle = [IO.File]::Open($Image, 'Open', 'ReadWrite', 'None')
    try {
        if ($Offset -lt 0 -or $Offset -ge 64MB -or $handle.Length -ne (64MB + 512)) {
            throw 'Unexpected fixed VHD layout.'
        }
        $handle.Position = $Offset
        $handle.WriteByte($Value)
    } finally { $handle.Dispose() }
}

function Get-FixturePayloadHash([string] $Image) {
    $bytes = [IO.File]::ReadAllBytes($Image)
    if ($bytes.Length -ne (64MB + 512)) { throw 'Unexpected fixed VHD length.' }
    $hash = [Security.Cryptography.SHA256]::Create()
    try { return [Convert]::ToBase64String($hash.ComputeHash($bytes, 0, 64MB)) }
    finally { $hash.Dispose() }
}

function Read-FixtureWindow([string] $Target, [string] $Offset) {
    $rows = & $Binary --device --dump --offset "0x$Offset" -- $Target
    if ($LASTEXITCODE -ne 0 -or @($rows).Count -ne 16) {
        throw "Unable to reopen the complete disposable device window at $Offset."
    }
    $expectedOffset = [Convert]::ToInt64($Offset, 16)
    $bytes = foreach ($row in $rows) {
        $fields = @(($row.Split('|')[0].Trim()) -split '\s+')
        if ($fields.Count -ne 17 -or [Convert]::ToInt64($fields[0], 16) -ne $expectedOffset) {
            throw "Unexpected device data row at $expectedOffset."
        }
        foreach ($field in $fields[1..16]) { [Convert]::ToByte($field, 16) }
        $expectedOffset += 16
    }
    return [byte[]] $bytes
}

function Select-FixtureDevice([string] $Target) {
    Send-Key F9
    # The editor key bar also says Files; wait for the picker's own key bar.
    Expect-Screen 'FilHis'
    Send-Key F3 0 $alt
    Expect-Screen ' Devices '
    Send-Key F3
    Expect-Screen 'F3 checks write access'
    [PromptConsole]::Clipboard($Target)
    Send-Key V 22 $control
    Expect-Screen $Target
    Send-Key F3
}

function Exercise-FixturePatch([string] $Name, [string] $Target, [string] $Offset,
        [string] $Kind, [byte] $Value, [bool] $CommitWrite) {
    Exercise $Name ([byte[]](3, 5, 7)) {
        Select-FixtureDevice $Target
        Expect-Screen "$Kind device, write enabled"
        Expect-Screen 'Sector  logical'
        Send-Key Enter 13
        Expect-Screen 'Device RW'
        Send-Key F4
        Send-Key F2
        Send-Key F5
        [PromptConsole]::Clipboard($Offset)
        Send-Key V 22 $control
        Send-Key Enter 13
        Expect-Screen ($Offset.PadLeft(8, '0') + ':')
        Send-Key F3
        Expect-Screen 'EDITMODE'
        foreach ($digit in $Value.ToString('X2').ToCharArray()) {
            # ConsoleKey values for 0-9 and A-F match the ASCII code points.
            $keyCode = [int] $digit
            Send-Key ([ConsoleKey] $keyCode) $keyCode
        }
        Send-Key F9
        Expect-Screen 'Y writes | Esc cancels'
        if ($CommitWrite) {
            Send-Key Y 121
            # Hex hides ordinary hints. The updated title flag appears only
            # after flush and readback complete, and we reopen below.
            Expect-Screen 'FUO' 'EDITMODE' 10
        } else {
            Send-Key Escape
            Expect-Screen 'Pending edits retained'
            Send-Key Escape
            Expect-Screen 'Quit' 'EDITMODE'
        }
    }
}

function Exercise-WindowsDevices {
    $physical = New-DeviceFixtureImage 'raw-physical'
    $expected = Join-Path $root 'expected-physical.vhd'
    $offset = '100000'
    $patch = [byte] 0xA5
    Set-FixtureByte $physical 1MB 0x11
    Copy-Item -LiteralPath $physical -Destination $expected
    Set-FixtureByte $expected 1MB $patch
    try {
        Mount-DiskImage -ImagePath $physical -Access ReadWrite -NoDriveLetter | Out-Null
        $disk = Get-FixtureDisk $physical
        Set-Disk -InputObject $disk -IsOffline $true
        $target = '\\.\PhysicalDrive{0}' -f $disk.Number
        $original = [byte[]](Read-FixtureWindow $target $offset)
        if ($original[0] -ne 0x11) { throw 'Generated physical VHD marker is missing.' }
        Exercise-FixturePatch 'dev-cancel.bin' $target $offset 'Physical' $patch $false
        $afterCancel = [byte[]](Read-FixtureWindow $target $offset)
        if ([Convert]::ToBase64String($original) -ne [Convert]::ToBase64String($afterCancel)) {
            throw 'Cancel changed the physical VHD.'
        }
        Exercise-FixturePatch 'dev-write.bin' $target $offset 'Physical' $patch $true
        $original[0] = $patch
        $reopened = [byte[]](Read-FixtureWindow $target $offset)
        if ([Convert]::ToBase64String($original) -ne [Convert]::ToBase64String($reopened)) {
            throw 'Unexpected bytes after reopening the physical VHD.'
        }
    } finally {
        Remove-FixtureAttachment $physical
    }
    if ((Get-FixturePayloadHash $physical) -ne (Get-FixturePayloadHash $expected)) {
        throw 'The physical VHD did not preserve the surrounding bytes.'
    }

    $logical = New-DeviceFixtureImage 'logical-volume'
    $offset = '3000000'
    try {
        Mount-DiskImage -ImagePath $logical -Access ReadWrite -NoDriveLetter | Out-Null
        $disk = Get-FixtureDisk $logical
        if ($disk.IsOffline) { Set-Disk -InputObject $disk -IsOffline $false }
        Initialize-Disk -InputObject (Get-FixtureDisk $logical) -PartitionStyle MBR
        $disk = Get-FixtureDisk $logical
        $partition = New-Partition -DiskNumber $disk.Number -AssignDriveLetter -UseMaximumSize
        Format-Volume -Partition $partition -FileSystem FAT32 -Confirm:$false -Force | Out-Null
        $drive = (Get-Partition -DiskNumber $disk.Number -PartitionNumber $partition.PartitionNumber).DriveLetter
        if ($drive -notmatch '^[A-Z]$') { throw 'The disposable volume has no verified drive letter.' }
        $target = '\\.\{0}:' -f $drive
        $busyPath = '{0}:\busy.bin' -f $drive
        [IO.File]::WriteAllBytes($busyPath, [byte[]](11, 13, 17))
        $busy = [IO.File]::OpenRead($busyPath)
        try {
            Exercise 'vol-busy.bin' ([byte[]](3, 5, 7)) {
                Select-FixtureDevice $target
                Expect-Screen 'denied' 'write enabled'
                # Open Device, the Devices list and Files each close on Esc.
                Send-Key Escape
                Expect-Screen ' Devices ' 'Open Device'
                Send-Key Escape
                Expect-Screen 'FilHis' ' Devices '
                Send-Key Escape
            }
        } finally { $busy.Dispose() }
        $original = [byte[]](Read-FixtureWindow $target $offset)
        $patch = $original[0] -bxor 0xA5
        Exercise-FixturePatch 'vol-write.bin' $target $offset 'Logical' $patch $true
        $original[0] = $patch
        $reopened = [byte[]](Read-FixtureWindow $target $offset)
        if ([Convert]::ToBase64String($original) -ne [Convert]::ToBase64String($reopened)) {
            throw 'Unexpected bytes after reopening the locked volume.'
        }
        if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($busyPath)) -ne 'Cw0R') {
            throw 'The ordinary file on the volume changed.'
        }
    } finally {
        Remove-FixtureAttachment $logical
    }
}
