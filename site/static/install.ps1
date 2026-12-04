& {
  $ErrorActionPreference = 'Stop'
  $ProgressPreference = 'SilentlyContinue'
  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

  $releases = if ($env:SOSIE_RELEASES_URL) { $env:SOSIE_RELEASES_URL } else { 'https://github.com/stickerdaniel/sosie/releases' }
  $dir = if ($env:SOSIE_INSTALL_DIR) { $env:SOSIE_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'sosie\bin' }

  $arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
  if ($arch -notin 'AMD64', 'ARM64') {
    Write-Error "sosie install: sosie has no build for the $arch CPU"
    return
  }

  $version = $env:SOSIE_VERSION
  if (-not $version) {
    $request = [Net.WebRequest]::Create("$releases/latest")
    $request.AllowAutoRedirect = $false
    $response = $request.GetResponse()
    try { $location = $response.Headers['Location'] } finally { $response.Close() }
    if (-not $location) {
      Write-Error "sosie install: $releases/latest names no release"
      return
    }
    $version = ($location -split '/')[-1]
  }
  $version = "$version" -replace '^v', ''
  if ($version -notmatch '^[0-9][0-9A-Za-z.+-]*$') {
    Write-Error "sosie install: `"$version`" is no sosie version"
    return
  }

  $name = "sosie-$version-win32-x64"
  $archive = "$name.zip"
  $base = "$releases/download/v$version"
  $tmp = Join-Path ([IO.Path]::GetTempPath()) ("sosie-" + [IO.Path]::GetRandomFileName())
  New-Item -ItemType Directory -Path $tmp | Out-Null
  try {
    Write-Host "sosie install: downloading $archive"
    Invoke-WebRequest -UseBasicParsing -Uri "$base/$archive" -OutFile (Join-Path $tmp $archive)
    Invoke-WebRequest -UseBasicParsing -Uri "$base/SHA256SUMS" -OutFile (Join-Path $tmp 'SHA256SUMS')

    $want = Get-Content (Join-Path $tmp 'SHA256SUMS') |
      ForEach-Object { $hash, $file = $_ -split '\s+', 2; if ($file -eq $archive -or $file -eq "*$archive") { $hash.ToLowerInvariant() } } |
      Select-Object -First 1
    if (-not $want) {
      Write-Error "sosie install: SHA256SUMS of v$version lists no $archive"
      return
    }
    $got = (Get-FileHash -Algorithm SHA256 -Path (Join-Path $tmp $archive)).Hash.ToLowerInvariant()
    if ($got -ne $want) {
      Write-Error "sosie install: $archive has SHA-256 $got, SHA256SUMS lists $want; nothing was installed"
      return
    }

    Expand-Archive -Path (Join-Path $tmp $archive) -DestinationPath $tmp
    $exe = Join-Path $tmp "$name\sosie.exe"
    if (-not (Test-Path -PathType Leaf $exe)) {
      Write-Error "sosie install: $archive holds no $name\sosie.exe"
      return
    }

    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    Copy-Item -Force $exe (Join-Path $dir 'sosie.exe')
  } finally {
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $tmp
  }

  $installed = Join-Path $dir 'sosie.exe'
  Write-Host "sosie install: installed $installed"
  & $installed --version

  $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
  try {
    $user = $key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
    $entries = @("$user" -split ';' | Where-Object { $_ })
    if ($entries -notcontains $dir) {
      $key.SetValue('Path', ((@($dir) + $entries) -join ';'), [Microsoft.Win32.RegistryValueKind]::ExpandString)
      [Environment]::SetEnvironmentVariable('SOSIE_INSTALL_PATH_CHANGED', [NullString]::Value, 'User')
      Write-Host "sosie install: added $dir to your user PATH; open a new terminal to use sosie"
    }
  } finally {
    $key.Close()
  }
  if (($env:Path -split ';') -notcontains $dir) { $env:Path = "$dir;$env:Path" }
}
