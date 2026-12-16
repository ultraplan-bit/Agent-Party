# The official installer may exit its host. Run it separately so PATH setup still runs.
$cmd = @'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 3072
$p = @($env:HTTPS_PROXY, $env:https_proxy, $env:HTTP_PROXY, $env:http_proxy) | Where-Object { $_ } | Select-Object -First 1
if ($p) { try {
  $u = [Uri]$p
  if ($u.Scheme -in 'http', 'https') {
    $w = New-Object Net.WebProxy("$($u.Scheme)://$($u.Authority)")
    if ($u.UserInfo) {
      $a = $u.UserInfo -split ':', 2
      $pw = if ($a.Length -gt 1) { [Uri]::UnescapeDataString($a[1]) } else { '' }
      $w.Credentials = New-Object Net.NetworkCredential([Uri]::UnescapeDataString($a[0]), $pw)
    }
    [Net.WebRequest]::DefaultWebProxy = $w
  }
} catch {} }
$s = irm https://claude.ai/install.ps1 -ErrorAction Stop
if ($s -isnot [string] -or $s.TrimStart() -match '^<(!DOCTYPE|html)\b') {
  Write-Error 'Claude Code installer returned HTML (region/network unavailable).'
  exit 1
}
iex $s
'@
& powershell.exe -NoProfile -ExecutionPolicy Bypass -EncodedCommand ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($cmd)))
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$bin = Join-Path $HOME '.local\bin'
if (-not (Test-Path -LiteralPath (Join-Path $bin 'claude.exe') -PathType Leaf)) { exit 0 }

# A PATH error must not trigger a second installation via npm.
$ErrorActionPreference = 'Stop'
try {
    if ($bin.Contains(';')) { throw 'The installation directory contains a semicolon.' }
    $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
    $raw = $key.GetValue('Path', $null, 'DoNotExpandEnvironmentNames')
    $kind = if ($null -eq $raw) { 'ExpandString' } else { $key.GetValueKind('Path') }
    if ($kind -notin 'String', 'ExpandString') { throw 'Unexpected user PATH type.' }
    foreach ($entry in ($key.GetValue('Path', '') -split ';')) {
        if ($entry.Trim().Trim('"').Replace('/', '\').TrimEnd('\') -eq $bin) { exit 0 }
    }
    if ($raw -and !$raw.EndsWith(';')) { $raw += ';' }
    $key.SetValue('Path', ($raw + $bin), $kind)
    Add-Type -Name PathChange -Namespace AgentParty -MemberDefinition @'
        [System.Runtime.InteropServices.DllImport("user32.dll", CharSet=System.Runtime.InteropServices.CharSet.Unicode)]
        public static extern System.IntPtr SendMessageTimeout(System.IntPtr window, uint msg, System.UIntPtr wParam, string data, uint flags, uint timeout, out System.UIntPtr result);
'@
    $result = [UIntPtr]::Zero
    [void][AgentParty.PathChange]::SendMessageTimeout([IntPtr]0xffff, 0x1a, [UIntPtr]::Zero, 'Environment', 2, 1000, [ref]$result)
} catch {
    Write-Warning "Claude Code installed. Could not refresh user PATH: $_"
} finally {
    if ($key) { $key.Dispose() }
}
exit 0
