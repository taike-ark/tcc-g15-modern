using System.Diagnostics;
using System.Reflection;

namespace TccG15.Tests;

public static class Program
{
    public static int Main(string[] args)
    {
        string? filter = args.Length > 0 ? args[0] : null;
        var stopwatch = Stopwatch.StartNew();

        List<(string Name, MethodInfo Method)> tests = Discover(filter);
        int passed = 0;
        var failures = new List<(string Name, Exception Error)>();

        foreach ((string name, MethodInfo method) in tests)
        {
            var instance = Activator.CreateInstance(method.DeclaringType!);
            try
            {
                method.Invoke(instance, null);
                passed++;
                Console.WriteLine($"  PASS  {name}");
            }
            catch (TargetInvocationException tie)
            {
                Exception inner = tie.InnerException ?? tie;
                failures.Add((name, inner));
                Console.WriteLine($"  FAIL  {name}");
                Console.WriteLine($"        {inner.GetType().Name}: {inner.Message}");
            }
        }

        stopwatch.Stop();
        Console.WriteLine();
        Console.WriteLine($"{passed} passed, {failures.Count} failed, {tests.Count} total in {stopwatch.ElapsedMilliseconds} ms");
        if (failures.Count > 0)
        {
            Console.WriteLine("failed tests:");
            foreach ((string name, Exception error) in failures)
            {
                Console.WriteLine($"  - {name}: {error.Message}");
            }

            return 1;
        }

        return 0;
    }

    private static List<(string Name, MethodInfo Method)> Discover(string? filter)
    {
        var result = new List<(string, MethodInfo)>();
        foreach (Type type in typeof(Program).Assembly.GetTypes().OrderBy(t => t.Name, StringComparer.Ordinal))
        {
            if (!type.IsClass || type.IsAbstract)
            {
                continue;
            }

            foreach (MethodInfo method in type.GetMethods(BindingFlags.Public | BindingFlags.Instance))
            {
                if (method.GetCustomAttribute<FactAttribute>() is null || method.GetParameters().Length != 0)
                {
                    continue;
                }

                string name = $"{type.Name}.{method.Name}";
                if (filter is not null && !name.Contains(filter, StringComparison.OrdinalIgnoreCase))
                {
                    continue;
                }

                result.Add((name, method));
            }
        }

        return result;
    }
}
