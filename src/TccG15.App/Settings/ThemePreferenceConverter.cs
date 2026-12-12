using System.Text.Json;
using System.Text.Json.Serialization;
using TccG15.Core.Protocol;
using TccG15.Core.Settings;

namespace TccG15.App.Settings;

/// <summary>主题枚举宽容解析:未知/未来值回退 System,而不是让整份配置反序列化失败。</summary>
internal sealed class ThemePreferenceConverter : JsonConverter<ThemePreference>
{
    public override ThemePreference Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
    {
        if (reader.TokenType == JsonTokenType.String)
        {
            string? text = reader.GetString();
            return Enum.TryParse(text, ignoreCase: true, out ThemePreference parsed) && Enum.IsDefined(parsed)
                ? parsed
                : ThemePreference.System;
        }

        if (reader.TokenType == JsonTokenType.Number && reader.TryGetInt32(out int value) &&
            Enum.IsDefined(typeof(ThemePreference), value))
        {
            return (ThemePreference)value;
        }

        reader.Skip();
        return ThemePreference.System;
    }

    public override void Write(Utf8JsonWriter writer, ThemePreference value, JsonSerializerOptions options) =>
        writer.WriteStringValue(value.ToString());
}

/// <summary>热模式枚举宽容解析:未知/未来值回退 Balanced,避免整份配置回退默认。</summary>
internal sealed class ThermalModeJsonConverter : JsonConverter<ThermalMode>
{
    public override ThermalMode Read(ref Utf8JsonReader reader, Type typeToConvert, JsonSerializerOptions options)
    {
        if (reader.TokenType == JsonTokenType.String)
        {
            string? text = reader.GetString();
            return Enum.TryParse(text, ignoreCase: true, out ThermalMode parsed) && Enum.IsDefined(parsed)
                ? parsed
                : ThermalMode.Balanced;
        }

        if (reader.TokenType == JsonTokenType.Number && reader.TryGetInt32(out int value) &&
            Enum.IsDefined(typeof(ThermalMode), value))
        {
            return (ThermalMode)value;
        }

        reader.Skip();
        return ThermalMode.Balanced;
    }

    public override void Write(Utf8JsonWriter writer, ThermalMode value, JsonSerializerOptions options) =>
        writer.WriteStringValue(value.ToString());
}
