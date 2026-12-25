// 声のファイルに入る時刻の印（SSML の mark）を読む。PowerShell からは型が見えないので、ここだけ C#
public class Mark {
    public static string F(object s) {
        var o = new System.Text.StringBuilder();
        foreach (var m in ((Windows.Media.SpeechSynthesis.SpeechSynthesisStream)s).Markers)
            o.Append(m.Text).Append(' ').Append(m.Time.TotalSeconds.ToString(System.Globalization.CultureInfo.InvariantCulture)).Append(' ');
        return o.ToString();
    }
}
