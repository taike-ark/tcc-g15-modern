using System;
using System.Collections.Generic;
using System.IO;
using System.Text.Json;
using TccG15.Core.Devices;

namespace TccG15.App.Devices;

/// <summary>
/// 风扇拓扑缓存文件(<c>fans.json</c>)。只做「硬件拓扑」缓存,不写入用户配置;
/// 读写失败都静默降级为全量扫描。
/// </summary>
public static class FanTopologyStore
{
    private static readonly JsonSerializerOptions Options = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        WriteIndented = true,
    };

    public static IReadOnlyList<FanTopologyEntry>? TryLoad(string path)
    {
        try
        {
            if (!File.Exists(path))
            {
                return null;
            }

            Document? document = JsonSerializer.Deserialize<Document>(File.ReadAllText(path), Options);
            if (document?.Fans is null || document.Fans.Count == 0)
            {
                return null;
            }

            var entries = new List<FanTopologyEntry>(document.Fans.Count);
            foreach (Entry fan in document.Fans)
            {
                if (fan.FanId <= 0 || fan.Sensors is null)
                {
                    continue;
                }

                entries.Add(new FanTopologyEntry(fan.FanId, fan.Sensors));
            }

            return entries.Count > 0 ? entries : null;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or JsonException or NotSupportedException)
        {
            return null;
        }
    }

    public static void Save(string path, IReadOnlyList<FanTopologyEntry> entries)
    {
        try
        {
            string? directory = Path.GetDirectoryName(path);
            if (!string.IsNullOrEmpty(directory))
            {
                Directory.CreateDirectory(directory);
            }

            var document = new Document
            {
                Version = 1,
                Fans = new List<Entry>(entries.Count),
            };
            foreach (FanTopologyEntry entry in entries)
            {
                document.Fans.Add(new Entry
                {
                    FanId = entry.FanId,
                    Sensors = new List<int>(entry.SensorIds),
                });
            }

            File.WriteAllText(path, JsonSerializer.Serialize(document, Options));
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or NotSupportedException)
        {
            // 缓存写不了不影响启动。
        }
    }

    private sealed class Document
    {
        public int Version { get; set; }

        public List<Entry>? Fans { get; set; }
    }

    private sealed class Entry
    {
        public int FanId { get; set; }

        public List<int>? Sensors { get; set; }
    }
}
