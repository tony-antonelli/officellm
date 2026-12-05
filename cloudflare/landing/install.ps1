$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$manifest = if ($env:OFFICELLM_MANIFEST) { $env:OFFICELLM_MANIFEST } else { 'https://download.officellm.vn/version.json' }
$key = 'windows-x86_64'

if (-not [Environment]::Is64BitOperatingSystem) { throw 'OfficeLLM needs 64-bit Windows.' }

Write-Host 'OfficeLLM: looking up the latest version...'
$m = Invoke-RestMethod -Uri $manifest -UseBasicParsing
$list = @($m.versions)
$at = 0
for ($i = 0; $i -lt $list.Count; $i++) { if ($list[$i].version -eq $m.latest) { $at = $i; break } }
$hit = $null
for ($i = $at; $i -lt $list.Count; $i++) { if ($list[$i].files.$key) { $hit = $list[$i]; break } }
if (-not $hit) { throw 'OfficeLLM: no Windows build is listed yet.' }
$file = $hit.files.$key

$out = Join-Path $env:TEMP $file.name
Write-Host "OfficeLLM: downloading $($hit.version)..."
Invoke-WebRequest -Uri $file.url -OutFile $out -UseBasicParsing

if ($file.sha256) {
  $got = (Get-FileHash -Path $out -Algorithm SHA256).Hash.ToLowerInvariant()
  if ($got -ne $file.sha256) {
    Remove-Item -LiteralPath $out -Force
    throw 'OfficeLLM: checksum mismatch, the download is damaged. Please try again.'
  }
}

Unblock-File -LiteralPath $out
Write-Host "OfficeLLM: running the installer..."
Start-Process -FilePath $out -Wait
Remove-Item -LiteralPath $out -Force -ErrorAction SilentlyContinue
Write-Host "OfficeLLM $($hit.version) installed."
