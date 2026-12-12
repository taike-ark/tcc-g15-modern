using System.Collections;

namespace TccG15.Tests;

[AttributeUsage(AttributeTargets.Method)]
public sealed class FactAttribute : Attribute
{
}

public sealed class AssertionException : Exception
{
    public AssertionException(string message)
        : base(message)
    {
    }
}

/// <summary>
/// 极简断言。离线环境没有 xunit/nunit(无法还原 NuGet),这里用 30 行代码替代;
/// 等联网后可以整体替换成 xunit,测试方法体不用改。
/// </summary>
public static class Assert
{
    public static void True(bool condition, string? message = null)
    {
        if (!condition)
        {
            throw new AssertionException(message ?? "expected true");
        }
    }

    public static void False(bool condition, string? message = null)
    {
        if (condition)
        {
            throw new AssertionException(message ?? "expected false");
        }
    }

    public static void Null(object? value, string? message = null)
    {
        if (value is not null)
        {
            throw new AssertionException($"{message ?? "expected null"}: {value}");
        }
    }

    public static void NotNull(object? value, string? message = null)
    {
        if (value is null)
        {
            throw new AssertionException(message ?? "expected non-null");
        }
    }

    public static void Equal(int expected, int actual, string? message = null)
    {
        if (expected != actual)
        {
            throw new AssertionException($"{message ?? "values differ"}: expected {expected}, actual {actual}");
        }
    }

    public static void Equal(uint expected, uint actual, string? message = null)
    {
        if (expected != actual)
        {
            throw new AssertionException($"{message ?? "values differ"}: expected 0x{expected:X}, actual 0x{actual:X}");
        }
    }

    public static void Equal<T>(T expected, T actual, string? message = null)
    {
        if (!EqualityComparer<T>.Default.Equals(expected, actual))
        {
            throw new AssertionException($"{message ?? "values differ"}: expected {expected}, actual {actual}");
        }
    }

    public static void SequenceEqual<T>(IEnumerable<T> expected, IEnumerable<T> actual, string? message = null)
    {
        List<T> e = expected.ToList();
        List<T> a = actual.ToList();
        if (e.Count != a.Count)
        {
            throw new AssertionException($"{message ?? "lengths differ"}: expected {e.Count}, actual {a.Count} [{string.Join(",", a)}]");
        }

        for (int i = 0; i < e.Count; i++)
        {
            if (!EqualityComparer<T>.Default.Equals(e[i], a[i]))
            {
                throw new AssertionException($"{message ?? "sequence differs"} at {i}: expected {e[i]}, actual {a[i]}");
            }
        }
    }

    public static TException Throws<TException>(Action action, string? message = null)
        where TException : Exception
    {
        try
        {
            action();
        }
        catch (TException ex)
        {
            return ex;
        }
        catch (Exception ex)
        {
            throw new AssertionException($"{message ?? "wrong exception"}: expected {typeof(TException).Name}, got {ex.GetType().Name}: {ex.Message}");
        }

        throw new AssertionException($"{message ?? "no exception"}: expected {typeof(TException).Name}");
    }

    public static void Contains(string expectedSubstring, string? actual, string? message = null)
    {
        if (actual is null || !actual.Contains(expectedSubstring, StringComparison.Ordinal))
        {
            throw new AssertionException($"{message ?? "substring missing"}: '{expectedSubstring}' not in '{actual}'");
        }
    }

    public static void DoesNotContain(string unexpectedSubstring, string? actual, string? message = null)
    {
        if (actual is not null && actual.Contains(unexpectedSubstring, StringComparison.Ordinal))
        {
            throw new AssertionException($"{message ?? "unexpected substring"}: '{unexpectedSubstring}' found in '{actual}'");
        }
    }

    public static void Empty(IEnumerable collection, string? message = null)
    {
        foreach (object? _ in collection)
        {
            throw new AssertionException(message ?? "expected empty collection");
        }
    }
}
