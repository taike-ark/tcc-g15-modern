using System.Windows;
using System.Windows.Media.Animation;

namespace TccG15.Ui.Animation;

/// <summary>
/// 弹簧缓动：阻尼谐振子 x(t)=1−e^(−ζωt)(cos ω_d t + ζω/ω_d·sin ω_d t)。
/// 给 WPF 的 <see cref="EasingDoubleKeyFrame"/> 用，因此能带「过冲」而不是普通 ease-out。
/// </summary>
public sealed class SpringEase : EasingFunctionBase
{
    /// <summary>刚度 ω²；越大越快。</summary>
    public static readonly DependencyProperty StiffnessProperty = DependencyProperty.Register(
        nameof(Stiffness), typeof(double), typeof(SpringEase),
        new PropertyMetadata(260d));

    /// <summary>阻尼系数（2ζω）；越小回弹越明显，建议 12–26。</summary>
    public static readonly DependencyProperty DampingProperty = DependencyProperty.Register(
        nameof(Damping), typeof(double), typeof(SpringEase),
        new PropertyMetadata(18d));

    public double Stiffness
    {
        get => (double)GetValue(StiffnessProperty);
        set => SetValue(StiffnessProperty, value);
    }

    public double Damping
    {
        get => (double)GetValue(DampingProperty);
        set => SetValue(DampingProperty, value);
    }

    protected override Freezable CreateInstanceCore() => new SpringEase();

    protected override double EaseInCore(double normalizedTime)
    {
        double t = Math.Clamp(normalizedTime, 0d, 1d);
        double omega = Math.Sqrt(Math.Max(1d, Stiffness));
        double zeta = Damping / (2d * omega);

        if (zeta >= 1d)
        {
            // 临界/过阻尼：不振荡，单调趋近（带回 1 的小尾巴）。
            double e = Math.Exp(-omega * t);
            return 1d - (e * (1d + (omega * t)));
        }

        double damped = omega * Math.Sqrt(1d - (zeta * zeta));
        double envelope = Math.Exp(-zeta * omega * t);
        return 1d - (envelope * (Math.Cos(damped * t) + ((zeta * omega / damped) * Math.Sin(damped * t))));
    }
}
