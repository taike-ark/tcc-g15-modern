using TccG15.Core.Curve;

namespace TccG15.Tests;

public sealed class CurveTests
{
    private static FanCurve Line() => new("test", new[]
    {
        new CurvePoint(40, 0),
        new CurvePoint(60, 100),
        new CurvePoint(80, 200),
    }, hysteresisC: 3);

    [Fact]
    public void InterpolatesBetweenNodes()
    {
        var evaluator = new CurveEvaluator(Line());
        Assert.Equal(50, evaluator.Interpolate(50));
        Assert.Equal(150, evaluator.Interpolate(70));
    }

    [Fact]
    public void ClampsAtBothEnds()
    {
        var evaluator = new CurveEvaluator(Line());
        Assert.Equal(0, evaluator.Interpolate(20));
        Assert.Equal(200, evaluator.Interpolate(100));
    }

    [Fact]
    public void RisingSpeedIsImmediate()
    {
        var evaluator = new CurveEvaluator(Line());
        Assert.Equal(50, evaluator.Evaluate(50));
        Assert.Equal(150, evaluator.Evaluate(70));
    }

    [Fact]
    public void FallingSpeedHoldsInsideHysteresisBand()
    {
        var evaluator = new CurveEvaluator(Line());
        evaluator.Evaluate(70); // 150
        Assert.Equal(150, evaluator.Evaluate(69), "within 3C the speed holds");
        Assert.Equal(150, evaluator.Evaluate(68), "still inside the band");
        Assert.Equal(130, evaluator.Evaluate(66), "outside the band the speed drops");
    }

    [Fact]
    public void CurveKeepsFallingAsTemperatureDrops()
    {
        var evaluator = new CurveEvaluator(Line());
        evaluator.Evaluate(70);
        evaluator.Evaluate(66);
        evaluator.Evaluate(60);
        int final = evaluator.Evaluate(45);
        Assert.Equal(25, final);
    }

    [Fact]
    public void SpeedIsClampedToConfiguredLimits()
    {
        var curve = new FanCurve("limited", new[]
        {
            new CurvePoint(40, 0),
            new CurvePoint(90, 255),
        }, minSpeed: 60, maxSpeed: 200);

        var evaluator = new CurveEvaluator(curve);
        Assert.Equal(60, evaluator.Interpolate(40));
        Assert.Equal(200, evaluator.Interpolate(95));
    }

    [Fact]
    public void ValidationRejectsBadCurves()
    {
        Assert.NotNull(FanCurve.Validate(Array.Empty<CurvePoint>()));
        Assert.NotNull(FanCurve.Validate(new[] { new CurvePoint(40, 10) }));
        Assert.NotNull(FanCurve.Validate(new[] { new CurvePoint(60, 10), new CurvePoint(50, 20) }));
        Assert.NotNull(FanCurve.Validate(new[] { new CurvePoint(60, 10), new CurvePoint(60, 20) }));
        Assert.NotNull(FanCurve.Validate(new[] { new CurvePoint(10, 10), new CurvePoint(60, 20) }));
        Assert.Null(FanCurve.Validate(new[] { new CurvePoint(40, 10), new CurvePoint(60, 20) }));
    }

    [Fact]
    public void NormalizeSortsAndDeduplicates()
    {
        IReadOnlyList<CurvePoint> points = FanCurve.Normalize(new[]
        {
            new CurvePoint(70, 120),
            new CurvePoint(40, 10),
            new CurvePoint(70, 130),
        });

        Assert.Equal(2, points.Count);
        Assert.Equal(40, points[0].TempC);
        Assert.Equal(70, points[1].TempC);
        Assert.Equal(130, points[1].Speed);
    }

    [Fact]
    public void PresetsAreMonotonic()
    {
        foreach (FanCurve curve in new[] { CurveEvaluator.Presets.Quiet, CurveEvaluator.Presets.Balanced, CurveEvaluator.Presets.Performance })
        {
            Assert.Null(FanCurve.Validate(curve.Points), $"{curve.Name} preset must be valid");
            for (int temp = 30; temp < 100; temp++)
            {
                var evaluator = new CurveEvaluator(curve);
                int low = evaluator.Interpolate(temp);
                int high = evaluator.Interpolate(temp + 1);
                Assert.True(high >= low, $"{curve.Name} must be monotonic at {temp}C ({low} -> {high})");
            }
        }
    }
}
