# The official installer may exit its host. Run it separately so PATH setup still runs.
& powershell.exe -NoProfile -ExecutionPolicy Bypass -Command 'irm https://claude.ai/install.ps1 | iex'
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
