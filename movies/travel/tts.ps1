param([string]$list, [string]$dll)
[void][Reflection.Assembly]::LoadFrom($dll)
# OneCore の声（Ayumi・Sayaka・Ichiro・Haruka）。list: UTF-8 の TSV（出力 wav・声の名前・SSML）
$ra = [Reflection.Assembly]::LoadFrom("$env:windir\Microsoft.NET\Framework64\v4.0.30319\System.Runtime.WindowsRuntime.dll")
[void][Windows.Media.SpeechSynthesis.SpeechSynthesizer,Windows.Media.SpeechSynthesis,ContentType=WindowsRuntime]
[void][Windows.Storage.Streams.IInputStream,Windows.Storage.Streams,ContentType=WindowsRuntime]
[void][Windows.Storage.Streams.DataReader,Windows.Storage.Streams,ContentType=WindowsRuntime]
$as = $ra.GetType('System.WindowsRuntimeSystemExtensions').GetMethods() | ? { $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | select -First 1
function Wait-Op($op, $t) { $k = $as.MakeGenericMethod($t).Invoke($null, @($op)); $k.Wait(); $k.Result }
$s = New-Object Windows.Media.SpeechSynthesis.SpeechSynthesizer
$v = [Windows.Media.SpeechSynthesis.SpeechSynthesizer]::AllVoices
# $v | % { Write-Host $_.DisplayName $_.Language }
foreach ($l in [IO.File]::ReadAllLines($list, [Text.Encoding]::UTF8)) {
  if (-not $l) { continue }
  $c = $l.Split("`t")
  $s.Voice = $v | ? { $_.DisplayName -eq $c[1] } | select -First 1
  $st = Wait-Op ($s.SynthesizeSsmlToStreamAsync($c[2])) ([Windows.Media.SpeechSynthesis.SpeechSynthesisStream])
  if ($c[2].Contains("<mark")) { [IO.File]::WriteAllText($c[0] + ".mk", [Mark]::F($st)) }
  $in = $ra.GetType('System.IO.WindowsRuntimeStreamExtensions').GetMethod('AsStreamForRead', [Type[]]@([Windows.Storage.Streams.IInputStream])).Invoke($null, @($st))
  $o = [IO.File]::Create($c[0]); $in.CopyTo($o); $o.Close(); $in.Dispose()
}
