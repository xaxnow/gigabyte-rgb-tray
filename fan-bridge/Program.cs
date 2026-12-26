using System.Diagnostics;
using System.Text.Json;
using LibreHardwareMonitor.Hardware;

// Ensure the PawnIO kernel driver (StartMode = Manual) is running before opening hardware sensors.
try
{
    using var sc = Process.Start(new ProcessStartInfo("sc.exe", "start PawnIO")
    {
        UseShellExecute = false,
        CreateNoWindow = true,
        RedirectStandardOutput = true,
        RedirectStandardError = true,
    });
    sc?.WaitForExit(3000);
}
catch { }

var computer = new Computer
{
    IsCpuEnabled = true,
    IsGpuEnabled = true,
    IsMotherboardEnabled = true,
    IsControllerEnabled = true,
};

computer.Open();
var visitor = new UpdateVisitor();

IEnumerable<IHardware> AllHardware()
{
    foreach (var hw in computer.Hardware)
    {
        yield return hw;
        foreach (var sub in hw.SubHardware)
            yield return sub;
    }
}

void RestoreAll()
{
    foreach (var hw in AllHardware())
    {
        foreach (var sensor in hw.Sensors)
        {
            if (sensor.SensorType == SensorType.Control && sensor.Control != null)
            {
                try { sensor.Control.SetDefault(); } catch { }
            }
        }
    }
}

try
{
    string? line;
    while ((line = Console.ReadLine()) != null)
    {
        if (string.IsNullOrWhiteSpace(line)) continue;
        using var doc = JsonDocument.Parse(line);
        var cmd = doc.RootElement.GetProperty("cmd").GetString();

        if (cmd == "poll")
        {
            computer.Accept(visitor);
            float? cpuTemp = null;
            float? gpuTemp = null;
            var fans = new List<object>();

            foreach (var hw in AllHardware())
            {
                foreach (var s in hw.Sensors)
                {
                    if (s.SensorType == SensorType.Temperature && s.Value.HasValue && s.Value.Value > 0.1f)
                    {
                        if (hw.HardwareType == HardwareType.Cpu &&
                            (cpuTemp == null || s.Name.Contains("Package", StringComparison.OrdinalIgnoreCase) || s.Name.Contains("Tctl", StringComparison.OrdinalIgnoreCase)))
                        {
                            cpuTemp = s.Value.Value;
                        }
                        else if ((hw.HardwareType == HardwareType.GpuNvidia || hw.HardwareType == HardwareType.GpuAmd) && gpuTemp == null)
                        {
                            gpuTemp = s.Value.Value;
                        }
                    }
                    else if (s.SensorType == SensorType.Fan && s.Value.HasValue)
                    {
                        fans.Add(new { name = $"{hw.Name} / {s.Name}", rpm = MathF.Round(s.Value.Value) });
                    }
                }
            }

            Console.WriteLine(JsonSerializer.Serialize(new
            {
                ok = true,
                cpu_temp = cpuTemp,
                gpu_temp = gpuTemp,
                fans
            }));
        }
        else if (cmd == "set_all")
        {
            float duty = doc.RootElement.GetProperty("duty").GetSingle();
            duty = Math.Clamp(duty, 0f, 100f);
            int count = 0;

            foreach (var hw in AllHardware())
            {
                foreach (var s in hw.Sensors)
                {
                    if (s.SensorType == SensorType.Control && s.Control != null)
                    {
                        try
                        {
                            s.Control.SetSoftware(duty);
                            count++;
                        }
                        catch { }
                    }
                }
            }

            Console.WriteLine(JsonSerializer.Serialize(new { ok = true, controlled = count, duty }));
        }
        else if (cmd == "restore")
        {
            RestoreAll();
            Console.WriteLine("{\"ok\":true}");
        }
        else if (cmd == "quit")
        {
            RestoreAll();
            break;
        }
    }
}
finally
{
    RestoreAll();
    computer.Close();
}

sealed class UpdateVisitor : IVisitor
{
    public void VisitComputer(IComputer computer) => computer.Traverse(this);
    public void VisitHardware(IHardware hardware)
    {
        hardware.Update();
        foreach (var sub in hardware.SubHardware)
            sub.Update();
    }
    public void VisitSensor(ISensor sensor) { }
    public void VisitParameter(IParameter parameter) { }
}
