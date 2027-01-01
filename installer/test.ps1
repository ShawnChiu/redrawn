# Installs, updates and removes redrawn, and looks at what Windows has of it after each step. Starts neither redrawn nor the
# panel. Needs the rights of an administrator.
param(
    # The one to be released.
    [Parameter(Mandatory)] [string] $Package,
    # The same with a lower version.
    [Parameter(Mandatory)] [string] $Older,
    # Another one with the same version, as a release candidate has.
    [Parameter(Mandatory)] [string] $Candidate,
    # What `redrawn --version` begins with, such as 0.1.0-rc.1.
    [Parameter(Mandatory)] [string] $Version
)

$ErrorActionPreference = 'Stop'

# It would take away the redrawn of whoever runs this, with what they have set.
if (-not $env:GITHUB_ACTIONS) {
    throw 'This is only for the computers of GitHub.'
}

$folder = Join-Path $env:ProgramFiles 'redrawn'
$program = Join-Path $folder 'redrawn.exe'
$shortcut = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\redrawn.lnk'
$settings = Join-Path $env:APPDATA 'redrawn\config.toml'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$number = $Version -replace '-.*'

function Assert([bool] $Holds, [string] $What) {
    if (-not $Holds) { throw "Not so: $What" }
    Write-Host "  $What"
}

function Invoke-Installer([string] $What, [string[]] $Words, [int] $Expected = 0) {
    Write-Host $What
    $log = Join-Path $env:RUNNER_TEMP 'msiexec.log'
    $all = $Words + '/qn', '/norestart', '/l*v', "`"$log`""
    $code = (Start-Process msiexec.exe -ArgumentList $all -Wait -PassThru).ExitCode
    if ($code -ne $Expected) {
        Get-Content $log | Write-Host
        throw "msiexec ended with $code instead of $Expected"
    }
}

function Get-Entries {
    $all = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*'
    @(Get-ItemProperty $all | Where-Object { $_.PSObject.Properties['DisplayName'] -and $_.DisplayName -eq 'redrawn' })
}

function Get-OnPath {
    $path = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    @($path -split ';' | Where-Object { $_.TrimEnd('\') -eq $folder }).Count
}

function Get-Autostart {
    (Get-Item $run).GetValue('redrawn')
}

function Assert-Installed([string] $Number) {
    $entries = Get-Entries
    Assert ($entries.Count -eq 1) 'Windows lists it once'
    Assert ($entries[0].DisplayVersion -eq $Number) "as version $Number"
    $files = 'LICENSE', 'redrawn.exe', 'redrawn-gui.exe', 'THIRD-PARTY-LICENSES.txt'
    Assert (-not (Compare-Object $files (Get-ChildItem $folder -Name))) 'all files are there'
    Assert ("$(& $program --version)".StartsWith("redrawn $Version")) "redrawn --version says $Version"
    Assert ((Get-OnPath) -eq 1) 'its folder is on PATH once'
    $target = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut).TargetPath
    Assert ((Test-Path $shortcut) -and $target -eq (Join-Path $folder 'redrawn-gui.exe')) 'the Start menu opens the panel'
}

function Assert-Removed {
    Assert ((Get-Entries).Count -eq 0) 'Windows does not list it'
    Assert (-not (Test-Path $folder)) 'its folder is gone'
    Assert ((Get-OnPath) -eq 0) 'PATH is as before'
    Assert (-not (Test-Path $shortcut)) 'the Start menu is as before'
    Assert (Test-Path $settings) 'the settings are still there'
}

function Uninstall {
    Invoke-Installer 'Uninstall' '/x', (Get-Entries)[0].PSChildName
}

Assert ((Get-Entries).Count -eq 0) 'there is no redrawn yet'
New-Item -ItemType Directory -Force (Split-Path $settings) | Out-Null
Set-Content $settings '[look]'
if (-not (Test-Path $run)) { New-Item $run | Out-Null }

Invoke-Installer 'Install the older version' '/i', "`"$Older`""
Assert-Installed '0.0.1'
# As the panel does it.
Set-ItemProperty $run 'redrawn' "`"$program`""

Invoke-Installer 'Update to the candidate' '/i', "`"$Candidate`""
Assert-Installed $number
Assert ((Get-Autostart) -eq "`"$program`"") 'it still starts with Windows'

Invoke-Installer 'Update to the release with the same version' '/i', "`"$Package`""
Assert-Installed $number
Assert ((Get-Autostart) -eq "`"$program`"") 'it still starts with Windows'

Invoke-Installer 'Refuse to go back to the older version' '/i', "`"$Older`"" -Expected 1603
Assert-Installed $number

Uninstall
Assert-Removed
Assert ($null -eq (Get-Autostart)) 'it does not start with Windows any more'

Invoke-Installer 'Install without an older version' '/i', "`"$Package`""
Assert-Installed $number
$other = '"D:\elsewhere\redrawn.exe"'
Set-ItemProperty $run 'redrawn' $other
Uninstall
Assert-Removed
Assert ((Get-Autostart) -eq $other) 'a redrawn in another folder still starts with Windows'
