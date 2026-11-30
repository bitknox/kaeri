using System.Runtime.InteropServices;

namespace Kaeri.Windows.Player;

/// <summary>
/// Whether Direct3D draws in software here: the default adapter, the one mpv's d3d11 output
/// takes, is the Microsoft Basic Render Driver (WARP), as in a VM or a remote session with no
/// GPU, or there is no adapter at all. The engine then runs no upscaling shaders, whatever the
/// setting: on 30 November a VM's WARP froze the picture under ArtCNN (F27).
/// </summary>
static unsafe class SoftwareRenderer
{
    static readonly Lazy<bool> on = new(Probe);

    /// <summary>Asked once per run: the adapters don't change under a running app often enough to matter.</summary>
    public static bool On => on.Value;

    // DXGI_ADAPTER_DESC1, blittable: the description as a fixed buffer.
    [StructLayout(LayoutKind.Sequential)]
    struct AdapterDesc1
    {
        public fixed char Description[128];
        public uint VendorId, DeviceId, SubSysId, Revision;
        public nuint DedicatedVideoMemory, DedicatedSystemMemory, SharedSystemMemory;
        public uint LuidLow;
        public int LuidHigh;
        public uint Flags;
    }

    [DllImport("dxgi.dll")]
    static extern int CreateDXGIFactory1(in Guid riid, out IntPtr factory);

    static readonly Guid IdxgiFactory1 = new("770aae78-f26f-4dba-a829-253c83d1b387");
    const int DxgiErrorNotFound = unchecked((int)0x887A0002);
    const uint SoftwareFlag = 2; // DXGI_ADAPTER_FLAG_SOFTWARE
    // The Basic Render Driver's ids, which WARP reports as a hardware adapter.
    const uint MicrosoftVendor = 0x1414, BasicRenderDevice = 0x8C;

    static bool Probe()
    {
        IntPtr factory = IntPtr.Zero, adapter = IntPtr.Zero;
        try
        {
            if (CreateDXGIFactory1(IdxgiFactory1, out factory) < 0 || factory == IntPtr.Zero)
                return false;
            // IDXGIFactory1::EnumAdapters1 is the factory's 13th method (index 12).
            var factoryTable = *(IntPtr**)factory;
            var enumAdapters1 = (delegate* unmanaged[Stdcall]<IntPtr, uint, IntPtr*, int>)factoryTable[12];
            var found = enumAdapters1(factory, 0, &adapter);
            // No adapter at all: Direct3D can only draw in software.
            if (found == DxgiErrorNotFound)
                return true;
            if (found < 0 || adapter == IntPtr.Zero)
                return false;
            // IDXGIAdapter1::GetDesc1 is the adapter's 11th method (index 10).
            var adapterTable = *(IntPtr**)adapter;
            var getDesc1 = (delegate* unmanaged[Stdcall]<IntPtr, AdapterDesc1*, int>)adapterTable[10];
            AdapterDesc1 desc;
            if (getDesc1(adapter, &desc) < 0)
                return false;
            return (desc.Flags & SoftwareFlag) != 0
                || desc.VendorId == MicrosoftVendor && desc.DeviceId == BasicRenderDevice;
        }
        catch (Exception)
        {
            // Nothing known: the chain as ever, which a GPU runs.
            return false;
        }
        finally
        {
            Release(adapter);
            Release(factory);
        }
    }

    static void Release(IntPtr unknown)
    {
        if (unknown == IntPtr.Zero)
            return;
        var table = *(IntPtr**)unknown;
        ((delegate* unmanaged[Stdcall]<IntPtr, uint>)table[2])(unknown);
    }
}
