$ErrorActionPreference = 'Stop'
if ($env:CI_RUNNER_TYPE -ne 'github-hosted') { throw 'Requires a disposable runner' }
$dir = Join-Path $env:RUNNER_TEMP 'Ready Drop ü\ReadyDrop'
$installer = (Get-ChildItem target\candidate\delivery\*.exe).FullName
if (Test-Path $dir) { throw 'Expected a fresh installation' }
function Install-ReadyDropCandidate([string]$setup) {
    $rc = Start-Process -FilePath $setup -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=""$dir""" -Wait -PassThru
    if ($rc.ExitCode -ne 0) { throw "Install failed $($rc.ExitCode)" }
}
$base = (Get-ChildItem target\baseline\delivery\*.exe).FullName
$expected = Get-Content target\candidate\delivery\runtime.json -Raw | ConvertFrom-Json
Install-ReadyDropCandidate $base
$old = Get-Content "$dir\runtime.json" -Raw | ConvertFrom-Json
if ($old.build -ge $expected.build) { throw 'Expected an earlier baseline' }
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'ReadyDrop.lnk'
if (!(Test-Path $shortcut)) { throw 'Missing shortcut' }
$target = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut).TargetPath
if ($target -ne "$dir\readydrop.exe") { throw 'Wrong Start Menu target' }
function Check-Registration {
    $items = @(Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' |
      Where-Object { $_.DisplayName -like 'ReadyDrop*' -and $_.Publisher -eq 'madebydaniz' })
    if ($items.Count -ne 1 -or $items[0].DisplayIcon -notlike "*readydrop.exe*") { throw 'Per-user registration missing' }
}
Check-Registration
$baseProcess = Start-Process "$dir\readydrop.exe" -PassThru
$identity = Join-Path $env:LOCALAPPDATA 'ReadyDrop\installation-id'
try {
    for ($i=0; $i -lt 120 -and !(Test-Path $identity); $i++) { Start-Sleep -Milliseconds 250 }
    $prior = (Get-FileHash $identity).Hash
    if ($baseProcess.HasExited) { throw 'Baseline did not start' }
} finally {
    if (!$baseProcess.HasExited) { Stop-Process -Id $baseProcess.Id; $baseProcess.WaitForExit() }
}
Install-ReadyDropCandidate $installer
Check-Registration
$actual = Get-Content "$dir\runtime.json" -Raw | ConvertFrom-Json
if ($actual.build -ne $expected.build -or (Get-FileHash $identity).Hash -ne $prior) { throw 'Upgrade failed' }
if (!(Get-Acl "$dir\readydrop.exe").Owner) { throw 'Missing owner' }
$qa = Join-Path $env:RUNNER_TEMP 'Smoke'
Copy-Item -Recurse target\candidate\qa $qa
Set-Location $env:RUNNER_TEMP
python -X utf8 "$qa\smoke.py" $dir --launch --existing
if ($LASTEXITCODE) { throw 'Installed suite failed' }
$identity = Join-Path $env:LOCALAPPDATA 'ReadyDrop\installation-id'
$before = (Get-FileHash $identity).Hash
Install-ReadyDropCandidate $installer
if ((Get-FileHash $identity).Hash -ne $before) { throw 'Identity changed on reinstall' }
python -X utf8 "$qa\smoke.py" $dir --online-language
if ($LASTEXITCODE) { throw 'Live language installation failed' }
$remove = Start-Process "$dir\unins000.exe" -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait -PassThru
if ($remove.ExitCode -or (Test-Path $shortcut) -or (Test-Path "$dir\readydrop.exe") -or (Get-FileHash $identity).Hash -ne $before) {
    throw 'Uninstall failed or removed profile'
}
Write-Output 'Reinstall and uninstall retained the test identity'
