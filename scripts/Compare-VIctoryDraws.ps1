[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Far,
    [Parameter(Mandatory)][string]$Near,
    [ValidatePattern('^[a-fA-F0-9]{16}$')][string]$Shader
)

function Read-DrawGroups([string]$File) {
    $groups = @{}
    $pattern = '^\d+ list \S+ (?<kind>draw|indexed|mesh|indirect) (?<args>.*?)\[(?<shaders>[^\]]+)\] rtv=(?<formats>\[[^\]]+\]) variant=(?<variant>\w+)'
    $drops = '^\d+ list \S+ DROPPED (?<kind>\S+) \[(?<shaders>[^\]]*)\] rtv=(?<formats>\[[^\]]+\]) variant=(?<variant>\w+): (?<reason>.*)$'
    foreach ($line in [IO.File]::ReadLines((Resolve-Path -LiteralPath $File).Path)) {
        if ($line -match $drops) {
            $status = 'dropped'
            $detail = $Matches.reason
        } elseif ($line -match $pattern) {
            if ($Matches.kind -eq 'indirect' -and $Matches.args -match '^kind 2 ') { continue }
            $status = 'recorded'
            # Keep argument counts without addresses that change between recordings.
            $detail = ($Matches.args.Trim() -replace ' at 0x[\da-f]+$', '')
        } else {
            continue
        }
        $kind, $shaders, $formats, $variant = $Matches.kind, $Matches.shaders, $Matches.formats, $Matches.variant
        if ($Shader -and $shaders -notmatch $Shader) { continue }
        $key = "$status|$kind|$shaders|$formats|$variant"
        if (!$groups.ContainsKey($key)) {
            $groups[$key] = @{ Status = $status; Kind = $kind; Shaders = $shaders; Formats = $formats; Variant = $variant; Calls = 0; Details = @{} }
        }
        $group = $groups[$key]
        $group.Calls++
        $group.Details[$detail] = 1 + [int]$group.Details[$detail]
    }
    return $groups
}

function Format-Details($Group) {
    if ($null -eq $Group) { return '' }
    return ($Group.Details.Keys | Sort-Object | ForEach-Object { "$_ ($($Group.Details[$_]))" }) -join '; '
}

$farDraws = Read-DrawGroups $Far
$nearDraws = Read-DrawGroups $Near
foreach ($key in (@($farDraws.Keys) + @($nearDraws.Keys) | Sort-Object -Unique)) {
    $a, $b = $farDraws[$key], $nearDraws[$key]
    $farDetails = Format-Details $a
    $nearDetails = Format-Details $b
    $farCount, $nearCount = [int]$a.Calls, [int]$b.Calls
    if ($farCount -eq $nearCount -and $farDetails -eq $nearDetails) { continue }
    $group = if ($null -ne $a) { $a } else { $b }
    [pscustomobject]@{
        Status = $group.Status
        Kind = $group.Kind
        Shaders = $group.Shaders
        Targets = $group.Formats
        Variant = $group.Variant
        Far = $farCount
        Near = $nearCount
        FarDetails = $farDetails
        NearDetails = $nearDetails
    }
}
