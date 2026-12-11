# Sign files with the eToken of the release build machine, as OpenModelicaSetup's
# BuildWindowsRelease.sh signs the release installer, and verify the signatures.
#
#   windows-sign.ps1 <file or directory>...
#
# A directory stands for each .exe and .dll below it.
#
# TOKEN_PW, the eToken password (a Jenkins credential), unlocks the token without
# a SafeNet login. TOKEN_CERT, TOKEN_CONTAINER and TOKEN_CSP default to the values
# of the release build machine.
#
# SIGN_CACHE, a directory, keeps each signed file under the SHA-256 of the file
# before it was signed. A file that was signed before gets its old signature
# again, so that the same build output gives the same bytes and a client does not
# download it again. An entry that no run used for 30 days is deleted.
param([Parameter(Mandatory = $true, ValueFromRemainingArguments = $true)][string[]] $Paths)
$ErrorActionPreference = 'Stop'

$cert = if ($env:TOKEN_CERT) { $env:TOKEN_CERT } else { 'C:\dev\sign\osmc.cer' }
$container = if ($env:TOKEN_CONTAINER) { $env:TOKEN_CONTAINER } else { 'p11#1c15877afe5ca77f' }
$csp = if ($env:TOKEN_CSP) { $env:TOKEN_CSP } else { 'eToken Base Cryptographic Provider' }
if (-not $env:TOKEN_PW) {
  throw 'TOKEN_PW is not set'
}
$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
  Sort-Object FullName | Select-Object -Last 1
if (-not $signtool) {
  throw 'signtool.exe not found in the Windows 10 SDK'
}

$files = foreach ($path in $Paths) {
  if (Test-Path -LiteralPath $path -PathType Container) {
    Get-ChildItem -LiteralPath $path -Recurse -File -Include *.exe, *.dll | ForEach-Object FullName
  } else {
    (Resolve-Path -LiteralPath $path).Path
  }
}
if (-not $files) {
  throw "no files to sign in $Paths"
}
$sign = $files
$kept = @{}
if ($env:SIGN_CACHE) {
  New-Item -ItemType Directory -Force -Path $env:SIGN_CACHE | Out-Null
  $expired = (Get-Date).AddDays(-30)
  Get-ChildItem -LiteralPath $env:SIGN_CACHE -File | Where-Object LastWriteTime -lt $expired |
    Remove-Item -Force -ErrorAction SilentlyContinue
  $sign = foreach ($file in $files) {
    $entry = Join-Path $env:SIGN_CACHE (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
    try {
      Copy-Item -LiteralPath $entry -Destination $file
      (Get-Item -LiteralPath $entry).LastWriteTime = Get-Date
    } catch {
      $kept[$file] = $entry
      $file
    }
  }
  Write-Output "$(@($files).Count - @($sign).Count) files keep their signature from $env:SIGN_CACHE"
}

if ($sign) {
  Write-Output "signing $(@($sign).Count) files"
  # One call for all files, so the token is unlocked once.
  & $signtool.FullName sign /f $cert /csp $csp /kc "[{{$($env:TOKEN_PW)}}]=$container" `
    /tr http://timestamp.globalsign.com/tsa/r6advanced1 /fd SHA256 /td SHA256 $sign
  if ($LASTEXITCODE -ne 0) {
    throw 'signing failed'
  }
}
& $signtool.FullName verify /pa $files
if ($LASTEXITCODE -ne 0) {
  throw 'a signature does not verify'
}
# Through a rename, as another run can read the same entry.
foreach ($file in $kept.Keys) {
  $tmp = "$($kept[$file]).$PID.tmp"
  Copy-Item -LiteralPath $file -Destination $tmp
  Move-Item -LiteralPath $tmp -Destination $kept[$file] -Force
}
