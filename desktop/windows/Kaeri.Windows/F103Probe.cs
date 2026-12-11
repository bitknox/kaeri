#if KAERI_TESTING
using System.Reflection;
using System.Text;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;

namespace Kaeri.Windows;

/// <summary>
/// F103 (Fixtures build, diagnostic): at the window's close, what is still running that could call
/// back after the dispatcher is gone: every DispatcherTimer and DispatcherQueueTimer still going and
/// every animation not yet landed, in the window, the player and what they hold. With
/// KAERI_F103_CONTROL=1, a deliberate throw in a callback queued after the close: the positive
/// control that the crash log and the dump catch a throw on that path.
/// </summary>
static class F103Probe
{
    public static void AtClose(params object?[] owners)
    {
        var said = new StringBuilder();
        var seen = new HashSet<object>(ReferenceEqualityComparer.Instance);
        foreach (var owner in owners)
            if (owner is not null)
                Walk(owner, owner.GetType().Name, 0, said, seen);
        App.FixtureLog($"still running at the close:\n{(said.Length == 0 ? "(nothing found)\n" : said)}", null);
    }

    static void Walk(object owner, string path, int depth, StringBuilder said, HashSet<object> seen)
    {
        if (!seen.Add(owner))
            return;
        for (var type = owner.GetType(); type is not null && type != typeof(object); type = type.BaseType)
        {
            if (type.Namespace?.StartsWith("Kaeri", StringComparison.Ordinal) != true)
                break;
            foreach (var field in type.GetFields(BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public | BindingFlags.DeclaredOnly))
            {
                object? value;
                try
                {
                    value = field.GetValue(owner);
                }
                catch (Exception)
                {
                    continue;
                }
                var at = $"{path}.{field.Name}";
                switch (value)
                {
                    case null:
                        continue;
                    case DispatcherTimer timer when timer.IsEnabled:
                        said.Append($"  DispatcherTimer {at} every {timer.Interval.TotalMilliseconds} ms\n");
                        break;
                    case DispatcherQueueTimer queued when queued.IsRunning:
                        said.Append($"  DispatcherQueueTimer {at} every {queued.Interval.TotalMilliseconds} ms\n");
                        break;
                    case Delegate running when field.Name.Contains("animat", StringComparison.OrdinalIgnoreCase):
                        said.Append($"  animation not landed {at} -> {running.Method.Name}\n");
                        break;
                    default:
                        if (depth < 1 && value.GetType().Namespace?.StartsWith("Kaeri.Windows", StringComparison.Ordinal) == true && value is not string)
                            Walk(value, at, depth + 1, said, seen);
                        break;
                }
            }
        }
    }

    /// <summary>The positive control: a throw from a callback queued after the close.</summary>
    public static void Control(DispatcherQueue ui)
    {
        if (Environment.GetEnvironmentVariable("KAERI_F103_CONTROL") != "1")
            return;
        App.FixtureLog("positive control: a throw queued after the close", null);
        ui.TryEnqueue(() => throw new InvalidOperationException("F103 positive control"));
    }
}
#endif
