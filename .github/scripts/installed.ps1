$ErrorActionPreference = 'Stop'
if ($env:CI_RUNNER_TYPE -ne 'github-hosted') { throw 'Requires a disposable runner' }
$dir = Join-Path $env:RUNNER_TEMP 'Ready Drop ü\ReadyDrop'
$installer = (Get-ChildItem target\candidate\delivery\*.exe).FullName
if (Test-Path $dir) { throw 'Expected a fresh installation' }
function Install-ReadyDropCandidate {
    $rc = Start-Process -FilePath $installer -ArgumentList "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /DIR=""$dir""" -Wait -PassThru
    if ($rc.ExitCode -ne 0) { throw "Install failed $($rc.ExitCode)" }
}
Install-ReadyDropCandidate
$qa = Join-Path $env:RUNNER_TEMP 'Smoke'
Copy-Item -Recurse target\candidate\qa $qa
Set-Location $env:RUNNER_TEMP
python -X utf8 "$qa\smoke.py" $dir --launch
if ($LASTEXITCODE) { throw 'Installed suite failed' }
$identity = Join-Path $env:LOCALAPPDATA 'ReadyDrop\installation-id'
$before = (Get-FileHash $identity).Hash
Install-ReadyDropCandidate
if ((Get-FileHash $identity).Hash -ne $before) { throw 'Identity changed on reinstall' }
python -X utf8 "$qa\smoke.py" $dir --online-language
if ($LASTEXITCODE) { throw 'Live language installation failed' }
$remove = Start-Process "$dir\unins000.exe" -ArgumentList '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait -PassThru
if ($remove.ExitCode -or (Test-Path "$dir\readydrop.exe") -or (Get-FileHash $identity).Hash -ne $before) {
    throw 'Uninstall failed or removed profile'
}
Write-Output 'Reinstall and uninstall retained the test identity'
