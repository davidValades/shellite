# Windows PowerShell 5.1. Run inside a disposable Windows VM, never on a daily desktop.
[CmdletBinding(DefaultParameterSetName='Offline')]
param(
    [Parameter(ParameterSetName='Offline')][switch]$SelfTest,
    [Parameter(Mandatory, ParameterSetName='Guest')][switch]$DisposableGuest,
    [Parameter(Mandatory, ParameterSetName='Guest')][string]$Files,
    [Parameter(ParameterSetName='Guest')][ValidateRange(1,600)][int]$ObserveSeconds = 30,
    [Parameter(ParameterSetName='Guest')][string]$Report = (Join-Path $PWD 'explorer-events.json')
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

function Get-ExplorerStarts([object[]]$Events, [int]$Session) {
    foreach ($event in $Events) {
        if ($event.ProcessName -ieq 'explorer.exe' -and $event.SessionID -eq $Session) {
            [pscustomobject]@{
                Utc = [DateTime]::FromFileTimeUtc([long]$event.TIME_CREATED).ToString('o')
                ProcessId = [int]$event.ProcessID
                ParentProcessId = [int]$event.ParentProcessID
                Session = $Session
            }
        }
    }
}

function Get-ScenarioArguments([string]$Folder, [string]$File) {
    @(
        ('"' + $Folder + '"')
        ('/select,"' + $File + '"')
        'shell:ControlPanelFolder'
        'shell:MyComputerFolder'
        '--settings ms-settings:display'
    )
}

if ($PSCmdlet.ParameterSetName -eq 'Offline') {
    # No WMI, processes, UI or traces. PID 42 has already exited before inspection.
    $events = @(
        [pscustomobject]@{ ProcessName='EXPLORER.exe'; ProcessID=42; ParentProcessID=7; SessionID=4; TIME_CREATED=12345678 }
        [pscustomobject]@{ ProcessName='explorer.exe'; ProcessID=43; ParentProcessID=7; SessionID=5; TIME_CREATED=12345679 }
        [pscustomobject]@{ ProcessName='rust-explorer.exe'; ProcessID=44; ParentProcessID=7; SessionID=4; TIME_CREATED=12345680 }
    )
    $scenarios = @(Get-ScenarioArguments 'C:\one two' 'C:\one two\a,b.txt')
    if ($scenarios.Count -ne 5 -or $scenarios[1] -ne '/select,"C:\one two\a,b.txt"') { throw 'Incorrect arguments' }
    $found = @(Get-ExplorerStarts $events 4)
    if ($found.Count -ne 1 -or $found[0].ProcessId -ne 42 -or $found[0].ParentProcessId -ne 7) { throw 'Incorrect event classification' }
    if (@(Get-ExplorerStarts @() 4).Count -ne 0) { throw 'Incorrect empty result' }
    Write-Output 'Offline fixtures passed. No live trace was started.'
    return
}

if (!$DisposableGuest) { throw 'Explicit disposable guest mode is required.' }
$model = (Get-CimInstance Win32_ComputerSystem).Model
if ($model -notmatch '^(Virtual Machine|VMware Virtual Platform|VirtualBox|KVM|Standard PC \(.*\))$') {
    throw 'Only run this inside a disposable VM.'
}
$session = (Get-Process -Id $PID).SessionId
function Get-ResidentExplorer {
    Get-Process -Name explorer -ErrorAction SilentlyContinue | Where-Object SessionId -eq $session | Select-Object -ExpandProperty Id
}
if (@(Get-ResidentExplorer).Count) { throw 'Start in an Explorer-free guest. This script never stops Explorer.' }
$exe = (Get-Item -LiteralPath $Files).FullName
if ([IO.Path]::GetFileName($exe) -notin @('shellite-files.exe','rust-explorer.exe')) { throw 'Expected a Files executable.' }
if (Test-Path -LiteralPath $Report) { throw 'Choose a new report path.' }
$token = [guid]::NewGuid().ToString('N')
$source = "ShelliteStarts-$token"
$fixture = Join-Path $env:TEMP "Shellite check, $token"
$sample = Join-Path $fixture 'show me, please.txt'
$subscription = $null
$observed = [Collections.Generic.List[object]]::new()
function Receive-Starts {
    foreach ($event in @(Get-Event -SourceIdentifier $source -ErrorAction SilentlyContinue)) {
        $observed.Add($event.SourceEventArgs.NewEvent)
        Remove-Event -EventIdentifier $event.EventIdentifier
    }
}
function Test-Canary {
    # A short-lived process must be seen *after* it exits or the run is inconclusive.
    $canary = Start-Process -FilePath "$env:SystemRoot\System32\cmd.exe" -ArgumentList '/d /c exit 0' -WindowStyle Hidden -PassThru -Wait
    $until = [DateTime]::UtcNow.AddSeconds(8)
    do {
        Start-Sleep -Milliseconds 200
        Receive-Starts
        if ($observed | Where-Object { $_.ProcessName -ieq 'cmd.exe' -and $_.ProcessID -eq $canary.Id -and $_.ParentProcessID -eq $PID }) { return }
    } while ([DateTime]::UtcNow -lt $until)
    throw 'No process-start canary received. Result is inconclusive.'
}

try {
    $query = "SELECT * FROM Win32_ProcessStartTrace WHERE SessionID=$session AND (ProcessName='explorer.exe' OR ProcessName='cmd.exe')"
    $subscription = Register-CimIndicationEvent -Query $query -SourceIdentifier $source
    Test-Canary
    if (@(Get-ResidentExplorer).Count) { throw 'Explorer appeared before scenarios started.' }
    New-Item -ItemType Directory -Path $fixture | Out-Null
    [IO.File]::WriteAllText($sample, 'Shellite test')
    $runs = @()
    foreach ($argument in (Get-ScenarioArguments $fixture $sample)) {
        $child = Start-Process -FilePath $exe -ArgumentList $argument -PassThru
        $runs += [pscustomobject]@{ Utc=[DateTime]::UtcNow.ToString('o'); ProcessId=$child.Id; Argument=$argument }
        Start-Sleep -Milliseconds 750
    }
    Write-Output "Verify the folder, selection, Control Panel, This PC and Settings. Exercise pins and shortcuts for $ObserveSeconds seconds."
    Start-Sleep -Seconds $ObserveSeconds
    Test-Canary
    Start-Sleep -Seconds 2
    Receive-Starts
    $starts = @(Get-ExplorerStarts $observed.ToArray() $session)
    $resident = @(Get-ResidentExplorer)
    $record = [pscustomobject]@{
        Session=$session; MachineModel=$model; Files=$exe; Runs=$runs; ExplorerStarts=$starts
        ResidentIds=$resident; CanaryChecks=2; EndUtc=[DateTime]::UtcNow.ToString('o')
    }
    $record | ConvertTo-Json -Depth 5 | Out-File -LiteralPath $Report -NoClobber -Encoding utf8
    if ($starts.Count -or $resident.Count) { throw "Explorer detected. Inspect $Report." }
    Write-Output "No Explorer start observed during the sample. Confirm the UI separately. Report: $Report"
} finally {
    if (Get-EventSubscriber -SourceIdentifier $source -ErrorAction SilentlyContinue) {
        Unregister-Event -SourceIdentifier $source
        Remove-Event -SourceIdentifier $source -ErrorAction SilentlyContinue
    }
    # Keep the fixture and windows for inspection. Discard the VM after the run.
}
