$ErrorActionPreference = 'Stop'
$sdk = Join-Path $env:RUNNER_TEMP 'windows-ai'
Invoke-WebRequest 'https://api.nuget.org/v3-flatcontainer/microsoft.windowsappsdk.ai/2.7.2/microsoft.windowsappsdk.ai.2.7.2.nupkg' -OutFile "$sdk.zip"
if ((Get-FileHash "$sdk.zip").Hash -ne '84ebdfff8bc32873fd0227bc2b50b6e8d869b0cf96773d5027fd67faf0952acc') {
  throw 'Unexpected Windows AI package checksum'
}
Expand-Archive "$sdk.zip" -DestinationPath $sdk
"READYDROP_WINDOWS_AI_METADATA=$sdk\metadata" >> $env:GITHUB_ENV
