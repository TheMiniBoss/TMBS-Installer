$roots = @(
    'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
    'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
    'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*'
)
$entries = @(Get-ItemProperty $roots -ErrorAction SilentlyContinue |
    Where-Object { $_.Publisher -match 'Image.Line' -and $_.DisplayName -match '^FL Studio(?:\s+[\d.]+)*\s*$' } |
    Sort-Object -Descending -Property @{ Expression = { try { [version]$_.DisplayVersion } catch { [version]'0.0' } } })
$current = $entries | Select-Object -First 1

switch ($env:TMBS_ACTION) {
    'status' {
        $installed = if ($current) { if ($current.DisplayVersion) { $current.DisplayVersion } else { 'Inconnue' } }
        $available = $null
        try {
            $page = (Invoke-WebRequest -UseBasicParsing -TimeoutSec 12 -Uri 'https://www.image-line.com/fl-studio/download?os=windows').Content
            $plain = [Net.WebUtility]::HtmlDecode(($page -replace '<[^>]+>', ' '))
            $match = [regex]::Match($plain, 'Version\s+(\d+\.\d+\.\d+\.\d+)\s*·\s*[\d.,]+\s*(?:MB|GB)\s*·\s*Windows', 'IgnoreCase')
            if ($match.Success) { $available = $match.Groups[1].Value }
        } catch { Write-Verbose $_.Exception.Message }
        $update = $false
        if ($available -and $installed -and $installed -ne 'Inconnue') {
            try { $update = [version]$available -gt [version]$installed } catch { Write-Verbose $_.Exception.Message }
        }
        @{ installed = $installed; available = $available; update = $update } | ConvertTo-Json -Compress
    }
    'install' {
        $temp = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
        [IO.Directory]::CreateDirectory($temp) | Out-Null
        $exe = Join-Path $temp 'FL-Studio-Setup.exe'
        try {
            Invoke-WebRequest -UseBasicParsing -TimeoutSec 1800 -Uri 'https://support.image-line.com/redirect/flstudio_win_installer' -OutFile $exe
            $signature = Get-AuthenticodeSignature -LiteralPath $exe
            if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(?i)\bImage[- ]Line\b') {
                throw 'La signature Image-Line du programme téléchargé est introuvable ou invalide.'
            }
            $process = Start-Process -FilePath $exe -Wait -PassThru
            if ($process.ExitCode -notin 0,3010,1641) { throw "Installateur FL Studio : code $($process.ExitCode)." }
        } finally {
            Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
    'remove' {
        if (-not $current) { throw 'Aucune installation FL Studio détectée.' }
        $line = $current.UninstallString
        if ($line -match '^"([^"]+\.exe)"\s*(.*)$' -or $line -match '^([A-Za-z]:\\.*?\.exe)\s*(.*)$') {
            $exe = $Matches[1]
            $arguments = $Matches[2]
            if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Désinstallateur FL Studio introuvable.' }
            $parameters = @{ FilePath = $exe; Wait = $true; PassThru = $true }
            if ($arguments) { $parameters.ArgumentList = $arguments }
            $process = Start-Process @parameters
            if ($process.ExitCode -notin 0,3010,1641) { throw "Désinstallateur FL Studio : code $($process.ExitCode)." }
        } else {
            throw 'Désinstallateur non reconnu. Utilisez Applications installées dans les paramètres Windows.'
        }
    }
}
