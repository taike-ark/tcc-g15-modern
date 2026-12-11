namespace TccG15.Core.Curve;

/// <summary>
/// 曲线求值器。**有状态**:记住上一次输出的占空比与温度,用于降速滞后。
/// 一个风扇一个实例(由采样线程独占,无锁、无分配)。
/// </summary>
public sealed class CurveEvaluator
{
    private readonly FanCurve _curve;
    private int _lastSpeed;
    private int? _lastTemp;

    public CurveEvaluator(FanCurve curve, int initialSpeed = 0)
    {
        _curve = curve ?? throw new ArgumentNullException(nameof(curve));
        _lastSpeed = Math.Clamp(initialSpeed, _curve.MinSpeed, _curve.MaxSpeed);
    }

    public FanCurve Curve => _curve;

    public int LastSpeed => _lastSpeed;

    /// <summary>
    /// 给定温度求目标占空比:
    /// 升速立即生效(防过热);降速必须等温度比上次动作点低 <see cref="FanCurve.HysteresisC"/> ℃ 以上,
    /// 否则维持当前转速,避免风扇在阈值附近反复升降。
    /// </summary>
    public int Evaluate(int tempC)
    {
        int target = Interpolate(tempC);

        if (target >= _lastSpeed)
        {
            _lastSpeed = target;
            _lastTemp = tempC;
            return _lastSpeed;
        }

        if (_lastTemp is int previous && tempC > previous - _curve.HysteresisC)
        {
            return _lastSpeed;
        }

        _lastSpeed = target;
        _lastTemp = tempC;
        return _lastSpeed;
    }

    /// <summary>纯函数部分:不改变状态,供 UI 预览与测试。</summary>
    public int Interpolate(int tempC)
    {
        IReadOnlyList<CurvePoint> pts = _curve.Points;
        if (pts.Count == 0)
        {
            return _curve.MinSpeed;
        }

        if (tempC <= pts[0].TempC)
        {
            return Clamp(pts[0].Speed);
        }

        if (tempC >= pts[^1].TempC)
        {
            return Clamp(pts[^1].Speed);
        }

        for (int i = 1; i < pts.Count; i++)
        {
            CurvePoint lo = pts[i - 1];
            CurvePoint hi = pts[i];
            if (tempC > hi.TempC)
            {
                continue;
            }

            int span = hi.TempC - lo.TempC;
            if (span <= 0)
            {
                return Clamp(hi.Speed);
            }

            double t = (tempC - lo.TempC) / (double)span;
            double value = lo.Speed + ((hi.Speed - lo.Speed) * t);
            return Clamp((int)Math.Round(value, MidpointRounding.AwayFromZero));
        }

        return Clamp(pts[^1].Speed);
    }

    private int Clamp(int speed) => Math.Clamp(speed, _curve.MinSpeed, _curve.MaxSpeed);

    /// <summary>预设曲线(UI 的「静音/均衡/性能」模板),速度单位 0..255。</summary>
    public static class Presets
    {
        public static FanCurve Quiet { get; } = new("静音", new[]
        {
            new CurvePoint(40, 0),
            new CurvePoint(55, 40),
            new CurvePoint(70, 110),
            new CurvePoint(80, 170),
            new CurvePoint(90, 230),
            new CurvePoint(95, 255),
        });

        public static FanCurve Balanced { get; } = new("均衡", new[]
        {
            new CurvePoint(40, 40),
            new CurvePoint(55, 90),
            new CurvePoint(70, 150),
            new CurvePoint(80, 200),
            new CurvePoint(90, 240),
            new CurvePoint(95, 255),
        });

        public static FanCurve Performance { get; } = new("性能", new[]
        {
            new CurvePoint(40, 120),
            new CurvePoint(50, 160),
            new CurvePoint(65, 200),
            new CurvePoint(75, 230),
            new CurvePoint(85, 255),
            new CurvePoint(95, 255),
        });
    }
}
