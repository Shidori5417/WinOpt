using LibreHardwareMonitor.Hardware;
using LibreHardwareMonitor.PawnIo;
using WinOpt.Core.Platform;

namespace WinOpt.App;

// One instance per live monitoring session. Only the sampling worker touches the computer.
internal sealed class CpuSensors : IDisposable
{
    private Computer? _computer;
    private bool _unavailable;

    public (SensorSample Sample, string? CpuHint) Read()
    {
        var sample = LiveMonitor.Sensors();
        if (!_unavailable)
        {
            try
            {
                if (_computer == null)
                {
                    _computer = new Computer { IsCpuEnabled = true };
                    _computer.Open();
                }
                var temperatures = new List<(string, float?)>();
                foreach (var cpu in _computer.Hardware.Where(h => h.HardwareType == HardwareType.Cpu))
                {
                    cpu.Update();
                    foreach (var sensor in cpu.Sensors)
                        if (sensor.SensorType == SensorType.Temperature)
                            temperatures.Add((sensor.Name, sensor.Value));
                }
                if (LiveMonitor.HighestCpuTemperature(temperatures) is double temperature)
                    return (sample with { CpuTemperature = Math.Max(sample.CpuTemperature ?? temperature, temperature) }, null);
                if (sample.CpuTemperature != null) return (sample, null);
                if (!PawnIo.IsInstalled)
                    return (sample, "CPU sıcaklığı alınamadı. PawnIO sürücüsü algılanmadı. WinOpt sürücü kurmaz.");
                if (!Services.Context.IsElevated)
                    return (sample, "PawnIO algılandı. CPU sıcaklığı için “Yönetici olarak yeniden başlat” seçeneğini deneyin.");
            }
            catch (Exception ex)
            {
                _unavailable = true;
                Services.Log($"CPU sensörü • {ex.Message}");
                Dispose();
            }
        }
        return (sample, sample.CpuTemperature == null
            ? "CPU sıcaklığı alınamadı. Donanım desteğini ve sensör erişim izinlerini kontrol edin." : null);
    }

    public void Dispose()
    {
        try { _computer?.Close(); }
        catch (Exception ex) { Services.Log($"CPU sensörü kapatılamadı • {ex.Message}"); }
        finally { _computer = null; }
    }
}
