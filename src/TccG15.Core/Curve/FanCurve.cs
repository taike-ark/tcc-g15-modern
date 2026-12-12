namespace TccG15.Core.Curve;

/// <summary>风扇曲线上的一个节点。<see cref="Speed"/> 使用固件单位 0..255。</summary>
public readonly record struct CurvePoint(int TempC, int Speed);

/// <summary>
/// 风扇曲线:温度 → 占空比的分段线性函数,带降速滞后,避免风扇忽高忽低。
/// 内部统一使用固件单位(0..255),UI 层负责 % 与 0..255 的换算。
/// </summary>
public sealed class FanCurve
{
    public const int TempMinC = 20;
    public const int TempMaxC = 105;
    public const int SpeedMin = 0;
    public const int SpeedMax = 255;

    public FanCurve(string name, IReadOnlyList<CurvePoint> points, int hysteresisC = 3, int minSpeed = SpeedMin, int maxSpeed = SpeedMax)
    {
        Name = name;
        Points = Normalize(points);
        HysteresisC = Math.Clamp(hysteresisC, 0, 15);

        int lo = Math.Clamp(minSpeed, SpeedMin, SpeedMax);
        int hi = Math.Clamp(maxSpeed, SpeedMin, SpeedMax);
        (MinSpeed, MaxSpeed) = lo <= hi ? (lo, hi) : (hi, lo);
    }

    public string Name { get; }

    public IReadOnlyList<CurvePoint> Points { get; }

    public int HysteresisC { get; }

    public int MinSpeed { get; }

    public int MaxSpeed { get; }

    /// <summary>把点的温度排序并去重(同温度保留后出现的速度)。</summary>
    public static IReadOnlyList<CurvePoint> Normalize(IReadOnlyList<CurvePoint> points)
    {
        if (points is null || points.Count == 0)
        {
            return Array.Empty<CurvePoint>();
        }

        var ordered = new List<CurvePoint>(points.Count);
        foreach (CurvePoint p in points)
        {
            ordered.Add(new CurvePoint(
                Math.Clamp(p.TempC, TempMinC, TempMaxC),
                Math.Clamp(p.Speed, SpeedMin, SpeedMax)));
        }

        ordered.Sort(static (a, b) => a.TempC.CompareTo(b.TempC));

        var result = new List<CurvePoint>(ordered.Count);
        foreach (CurvePoint p in ordered)
        {
            if (result.Count > 0 && result[^1].TempC == p.TempC)
            {
                result[^1] = p;
                continue;
            }

            result.Add(p);
        }

        return result;
    }

    /// <summary>校验并返回人类可读的错误;合法时返回 null。</summary>
    public static string? Validate(IReadOnlyList<CurvePoint> points, int minSpeed = SpeedMin, int maxSpeed = SpeedMax)
    {
        if (points is null || points.Count < 2)
        {
            return "曲线至少需要 2 个节点。";
        }

        int previousTemp = int.MinValue;
        foreach (CurvePoint p in points)
        {
            if (p.TempC is < TempMinC or > TempMaxC)
            {
                return $"温度 {p.TempC} ℃ 超出范围 {TempMinC}..{TempMaxC}。";
            }

            if (p.Speed is < SpeedMin or > SpeedMax)
            {
                return $"转速 {p.Speed} 超出 {SpeedMin}..{SpeedMax}。";
            }

            if (p.Speed < minSpeed || p.Speed > maxSpeed)
            {
                return $"转速 {p.Speed} 超出允许区间 {minSpeed}..{maxSpeed}。";
            }

            if (p.TempC <= previousTemp)
            {
                return "温度必须严格递增。";
            }

            previousTemp = p.TempC;
        }

        return null;
    }
}
