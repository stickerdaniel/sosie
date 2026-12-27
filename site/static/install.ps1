param([switch]$NoPath)

& {
  $ErrorActionPreference = 'Stop'
  $ProgressPreference = 'SilentlyContinue'
  [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

  $releases = if ($env:SOSIE_RELEASES_URL) { $env:SOSIE_RELEASES_URL.TrimEnd('/') } else { 'https://github.com/stickerdaniel/sosie/releases' }
  $dir = if ($env:SOSIE_INSTALL_DIR) { $env:SOSIE_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA 'sosie\bin' }
  $arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
  if ($arch -notin 'AMD64', 'ARM64') {
    throw "sosie install: sosie has no build for the $arch CPU. See https://github.com/stickerdaniel/sosie/blob/main/docs/install.md#build-from-source"
  }

  function Get-LatestVersion {
    $request = [Net.WebRequest]::Create("$releases/latest")
    $request.AllowAutoRedirect = $false
    $response = $request.GetResponse()
    try {
      $location = $response.Headers['Location']
      $path = ([uri]$releases).AbsolutePath
      if ([int]$response.StatusCode -in 301, 302, 303, 307, 308 -and
          $location -cmatch '\A(.*)tag/v([0-9]+\.[0-9]+\.[0-9]+)\z' -and
          $Matches[1] -cin "$releases/", "$path/", '') {
        return $Matches[2]
      }
      throw "sosie install: $releases/latest names no stable release"
    } finally {
      $response.Close()
    }
  }

  function Test-RegularFile($path) {
    try {
      $attributes = [IO.File]::GetAttributes($path)
    } catch [IO.FileNotFoundException] {
      return $false
    }
    if ($attributes -band [IO.FileAttributes]'Directory, ReparsePoint, Device' -or
        (Get-Item -LiteralPath $path -Force).LinkType -eq 'HardLink') {
      throw "sosie install: expected a regular file at $path"
    }
    return $true
  }

  function Open-InstallLock($path) {
    $wait = [Diagnostics.Stopwatch]::StartNew()
    while ($true) {
      try {
        return [IO.File]::Open($path, 'OpenOrCreate', 'ReadWrite', 'None')
      } catch [IO.IOException] {
        if ($wait.Elapsed.TotalSeconds -ge 60) {
          throw "sosie install: $dir is busy. Retry after the other installer finishes."
        }
        Start-Sleep -Milliseconds 100
      }
    }
  }

  function Get-Sha256($path) {
    $hash = [Security.Cryptography.SHA256]::Create()
    $stream = $null
    try {
      $stream = [IO.File]::OpenRead($path)
      return [BitConverter]::ToString($hash.ComputeHash($stream)).Replace('-', '')
    } finally {
      if ($stream) { $stream.Dispose() }
      $hash.Dispose()
    }
  }

  function Invoke-WhenFree($busy, $step) {
    $sharingViolation = 0x80070020
    $wait = $null
    while ($true) {
      try {
        return & $step
      } catch {
        $cause = $_.Exception.GetBaseException()
        $noFreePort = $cause -is [Net.Sockets.SocketException] -and $cause.SocketErrorCode -in 'AddressAlreadyInUse', 'NoBufferSpaceAvailable'
        if (!$noFreePort -and $cause.HResult -ne $sharingViolation) { throw }
      }
      if (-not $wait) {
        $wait = [Diagnostics.Stopwatch]::StartNew()
        Write-Host "sosie install: waiting up to 30 seconds for another program to close $busy"
      } elseif ($wait.Elapsed.TotalSeconds -ge 30) {
        throw "sosie install: another program still has $busy open. Close that program and retry."
      }
      Start-Sleep -Milliseconds 100
    }
  }

  function Publish-File($source, $destination, $sha256) {
    Invoke-WhenFree "$source or $destination" {
      if ((Get-Sha256 $source) -ne $sha256) { throw "sosie install: $source changed after its check" }
      if (Test-RegularFile $destination) {
        [IO.File]::Replace($source, $destination, [NullString]::Value)
      } else {
        [IO.File]::Move($source, $destination)
      }
    }
  }

  function Remove-Leftovers {
    foreach ($item in ([IO.DirectoryInfo]$dir).GetFileSystemInfos()) {
      if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { continue }
      try {
        if ($item -is [IO.DirectoryInfo]) {
          if ($item.Name -cmatch '\A\.sosie-update-(0|[1-9][0-9]{0,9})\z') {
            $number = $PID
            while (Test-Path -LiteralPath ($aside = Join-Path $dir ".sosie-update-$number")) { $number++ }
            [IO.Directory]::Move($item.FullName, $aside)
            [IO.Directory]::Delete($aside, $true)
          }
        } elseif ($item.Name -cmatch '\A(\.sosie-[0-9a-f]{32}\.(old\.zip|zip|exe|txt)|sosie\.exe~RF[0-9a-f]{1,16}\.TMP)\z') {
          $held = [IO.File]::Open($item.FullName, 'Open', 'Read', 'Delete')
          try { [IO.File]::Delete($item.FullName) } finally { $held.Dispose() }
        }
      } catch {}
    }
  }

  $dir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($dir)
  $installed = Join-Path $dir 'sosie.exe'
  $cache = Join-Path $dir '.sosie.zip'
  $stage = Join-Path $dir ('.sosie-' + [guid]::NewGuid().ToString('N'))
  $previous = "$stage.old.zip"
  $fresh = "$stage.zip"
  $exe = "$stage.exe"
  $sums = "$stage.txt"
  [IO.Directory]::CreateDirectory($dir) | Out-Null
  $lock = Open-InstallLock (Join-Path $dir '.sosie.lock')
  try {
    $hasExe = Test-RegularFile $installed
    $hasCache = Test-RegularFile $cache
    if ($env:SOSIE_CACHE_ONLY -eq '1' -and !$env:SOSIE_VERSION) { throw "sosie install: cache verification needs SOSIE_VERSION" }
    $version = if ($env:SOSIE_VERSION) { $env:SOSIE_VERSION -replace '^v', '' } else { Invoke-WhenFree 'the local ports' { Get-LatestVersion } }
    if ($version -notmatch '\A[0-9][0-9A-Za-z.+-]*\z') {
      throw "sosie install: `"$version`" is no sosie version"
    }

    $name = "sosie-$version-win32-x64"
    $archive = "$name.zip"
    $base = "$releases/download/v$version"
    Invoke-WhenFree 'the local ports' { Invoke-WebRequest -UseBasicParsing -Uri "$base/SHA256SUMS" -OutFile $sums }
    $entries = @([IO.File]::ReadAllLines($sums) | Where-Object { ($_ -split '\s+', 3)[1] -cin $archive, "*$archive" })
    if ($entries.Count -ne 1 -or $entries[0] -cnotmatch '\A([0-9a-fA-F]{64})\s+\S+\z') {
      throw "sosie install: expected one SHA-256 for $archive in SHA256SUMS"
    }
    $want = $Matches[1]

    $cached = if ($hasCache) {
      Invoke-WhenFree "$cache or $previous" {
        [IO.File]::Copy($cache, $previous, $true)
        Get-Sha256 $previous
      }
    }
    $download = $cached -ne $want
    $snapshot = if ($download) { $fresh } else { $previous }
    if ($download) {
      if ($env:SOSIE_CACHE_ONLY -eq '1') { throw "sosie install: the cached archive does not match $archive" }
      Write-Host "sosie install: downloading $archive"
      Invoke-WhenFree 'the local ports' { Invoke-WebRequest -UseBasicParsing -Uri "$base/$archive" -OutFile $snapshot }
      $got = Invoke-WhenFree $snapshot { Get-Sha256 $snapshot }
      if ($got -ne $want) {
        throw "sosie install: $archive has SHA-256 $got, SHA256SUMS lists $want"
      }
    }

    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $extracted = Invoke-WhenFree "$snapshot or $exe" {
      $zip = [IO.Compression.ZipFile]::OpenRead($snapshot)
      try {
        $programs = @($zip.Entries | Where-Object { $_.FullName -ceq "$name/sosie.exe" })
        if ($programs.Count -ne 1) { throw "sosie install: expected one $name/sosie.exe in $archive" }
        [IO.Compression.ZipFileExtensions]::ExtractToFile($programs[0], $exe, $true)
      } finally {
        $zip.Dispose()
      }
      Get-Sha256 $exe
    }
    $reuse = $hasExe -and (Get-Sha256 $installed) -eq $extracted
    $candidate = if ($reuse) { $installed } else { $exe }
    $output = @(& $candidate --version)
    if ($LASTEXITCODE -ne 0 -or $output.Count -ne 1 -or $output[0] -cne "sosie $version") {
      throw "sosie install: expected $archive to report sosie $version"
    }

    $exchange = @(if ($download) { $snapshot, $cache }) + @(if (-not $reuse) { $exe, $installed })
    Invoke-WhenFree ($exchange -join ' or ') {
      $exchange | Where-Object { [IO.File]::Exists($_) } | ForEach-Object { [IO.File]::Move($_, $_) }
    }
    $restore = $false
    try {
      if ($download) {
        Publish-File $snapshot $cache $want
        $restore = $hasCache
      }
      if (-not $reuse) { Publish-File $exe $installed $extracted }
      $restore = $false
    } finally {
      if ($restore) { Publish-File $previous $cache $cached }
    }
    try { [IO.File]::Delete((Join-Path $dir '.sosie.old.exe')) } catch {}
    try { Remove-Leftovers } catch {}
  } finally {
    Remove-Item -LiteralPath $previous, $fresh, $exe, $sums -Force -ErrorAction SilentlyContinue
    $lock.Dispose()
  }

  if ($reuse) { Write-Host "sosie install: verified $installed" }
  else { Write-Host "sosie install: installed $installed" }
  Write-Output "sosie $version"
  if ($NoPath) { return }
  try {
    if (($env:Path -split ';') -notcontains $dir) { $env:Path = "$dir;$env:Path" }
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
  } catch {
    Write-Warning -WarningAction Continue "sosie install: could not update your user PATH. Run $installed directly."
  }
}
